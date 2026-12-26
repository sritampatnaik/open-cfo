#if os(macOS)
import CryptoKit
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
    public init() {}

    private func read(_ url: URL) throws -> Data {
        guard url.isFileURL else { throw PDFReadError.invalid }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard (try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0) <= 100_000_000
        else { throw PDFReadError.oversized }
        return try Data(contentsOf: url)
    }

    private func digest(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    public func original(_ url: URL, matching id: String) throws -> Data {
        let data = try read(url)
        guard digest(data) == id else { throw PDFReadError.changed }
        return data
    }

    public func extract(_ url: URL, excluding ids: Set<String>) throws -> ParseResult {
        let data = try read(url)
        let id = digest(data)
        guard !ids.contains(id) else { throw PDFReadError.duplicate }
        guard let pdf = PDFDocument(data: data) else { throw PDFReadError.invalid }
        guard !pdf.isLocked else { throw PDFReadError.locked }
        guard pdf.pageCount > 0 else { throw PDFReadError.invalid }
        guard pdf.pageCount <= 500 else { throw PDFReadError.oversized }
        var pages: [String] = []
        var usedOCR = false
        for index in 0..<pdf.pageCount {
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
        let parsed = StatementParser.parse(text: pages.joined(separator: "\n"), filename: url.lastPathComponent, id: id)
        guard usedOCR else { return parsed }
        return ParseResult(statement: parsed.statement, warnings: ["Scan detected. Check OCR results."] + parsed.warnings)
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
