#if os(macOS)
import PDFKit
import Vision

public enum PDFReadError: LocalizedError {
    case invalid, locked, changed, duplicate, oversized
    public var errorDescription: String? {
        switch self {
        case .invalid: return "Unable to read this PDF."
        case .locked: return "This file is locked. Choose an unlocked copy."
        case .changed: return "The PDF changed during review. Import it again."
        case .duplicate: return "This PDF is already in the library or batch."
        case .oversized: return "Choose a PDF up to 100 MB and 500 pages."
        }
    }
}

/// Serialize extraction off the main thread, keeping one document and one
/// rasterized page in memory at a time, even for a large batch.
public actor PDFReader {
    private let settings: AISettings?
    private let automaticStillEnabled: @Sendable () async -> Bool

    public init(settings: AISettings? = nil, automaticStillEnabled: @escaping @Sendable () async -> Bool = { true }) {
        self.settings = settings
        self.automaticStillEnabled = automaticStillEnabled
    }

    private func read(_ url: URL) throws -> Data {
        guard url.isFileURL else { throw PDFReadError.invalid }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard (try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0) <= 100_000_000
        else { throw PDFReadError.oversized }
        let data = try Data(contentsOf: url)
        guard data.count <= 100_000_000 else { throw PDFReadError.oversized }
        return data
    }

    public func original(_ url: URL, matching id: String) throws -> Data {
        let data = try read(url)
        guard try RustCore.digest(data) == id else { throw PDFReadError.changed }
        return data
    }

    public func preview(_ url: URL, excluding ids: Set<String>, automatic: Bool = false) async throws
        -> (id: String, hint: MonthHint) {
        let header = try readText(url, excluding: ids, firstPageOnly: true)
        let enabled = automatic ? await automaticStillEnabled() : false
        try Task.checkCancellation()
        let hint = try StatementParser.detectMonth(text: header.text, filename: url.lastPathComponent,
                                                   automatic: enabled, settings: settings)
        return (header.id, hint)
    }

    public func extract(_ url: URL, excluding ids: Set<String>, automatic: Bool = false,
                        month: String? = nil, currency: String? = nil,
                        matching expectedID: String? = nil) async throws -> ParseResult {
        let document = try readText(url, excluding: ids, matching: expectedID, firstPageOnly: false)
        // OCR can take a while. Honor a pause or key removal before sending text.
        let enabled = automatic ? await automaticStillEnabled() : false
        try Task.checkCancellation()
        var parsed = try StatementParser.parse(text: document.text, filename: url.lastPathComponent,
                                               id: document.id, automatic: enabled, month: month,
                                               currency: currency, settings: settings)
        if document.usedOCR { parsed.warnings.insert("Scan detected. Check OCR results.", at: 0) }
        return parsed
    }

    /// Reports always use local extraction. Keep the exact bytes that the user
    /// reviews so choosing a different file on disk can't change the saved PDF.
    public func report(_ url: URL, kind: String) throws -> (report: Report, pdf: Data) {
        let document = try readText(url, excluding: [], firstPageOnly: false)
        let input = ["kind": kind, "filename": url.lastPathComponent, "text": document.text]
        let reply = try RustCore.raw("parseReport", input, pdf: document.data)
        var report = try JSONDecoder().decode(Report.self, from: reply)
        if document.usedOCR {
            report.warning = ["Scan detected. Check OCR results.", report.warning]
                .filter { !$0.isEmpty }.joined(separator: " ")
        }
        return (report, document.data)
    }

    private func readText(_ url: URL, excluding ids: Set<String>, matching expectedID: String? = nil,
                          firstPageOnly: Bool) throws -> (id: String, text: String, usedOCR: Bool, data: Data) {
        try Task.checkCancellation()
        let data = try read(url)
        let id = try RustCore.digest(data)
        if let expectedID, id != expectedID { throw PDFReadError.changed }
        guard !ids.contains(id) else { throw PDFReadError.duplicate }
        guard let pdf = PDFDocument(data: data) else { throw PDFReadError.invalid }
        guard !pdf.isLocked else { throw PDFReadError.locked }
        guard pdf.pageCount > 0 else { throw PDFReadError.invalid }
        guard pdf.pageCount <= 500 else { throw PDFReadError.oversized }
        var pages: [String] = []
        var usedOCR = false
        let count = firstPageOnly ? 1 : pdf.pageCount
        for index in 0..<count {
            try Task.checkCancellation()
            let text: String = try autoreleasepool {
                guard let page = pdf.page(at: index) else { throw PDFReadError.invalid }
                if let text = page.string, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    return text
                }
                usedOCR = true
                return try recognize(page)
            }
            pages.append(text)
        }
        try Task.checkCancellation()
        return (id, pages.joined(separator: "\n"), usedOCR, data)
    }

    private func recognize(_ page: PDFPage) throws -> String {
        let image = page.thumbnail(of: CGSize(width: 2000, height: 2400), for: .cropBox)
        guard let cgImage = image.cgImage(forProposedRect: nil, context: nil, hints: nil)
        else { throw PDFReadError.invalid }
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = false
        try VNImageRequestHandler(cgImage: cgImage).perform([request])
        // Vision often returns a separate observation for each table cell.
        let cells = (request.results ?? []).sorted { $0.boundingBox.midY > $1.boundingBox.midY }
        var rows: [[VNRecognizedTextObservation]] = []
        for cell in cells {
            if let previous = rows.last?.first?.boundingBox,
               abs(previous.midY - cell.boundingBox.midY) < previous.height * 0.5 {
                rows[rows.count - 1].append(cell)
            } else {
                rows.append([cell])
            }
        }
        return rows.map { row in
            row.sorted { $0.boundingBox.minX < $1.boundingBox.minX }
                .compactMap { $0.topCandidates(1).first?.string }.joined(separator: " ")
        }.joined(separator: "\n")
    }
}
#endif
