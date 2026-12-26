import Foundation

public struct ParseResult: Sendable {
    public var statement: Statement
    public let warnings: [String]
}

/// Text and OCR share the same conservative, line-oriented parser. All output
/// is a draft; signs and missing or wrapped lines need human review.
public enum StatementParser {
    private static let banks = [
        "Bank of America", "Standard Chartered", "Citibank", "Bank of Singapore", "Maybank",
        "OCBC", "DBS", "POSB", "UOB", "HSBC", "Citi", "American Express", "Chase",
        "Wells Fargo", "Barclays", "Revolut", "HDFC", "ICICI", "SBI", "Axis Bank"
    ]
    private static let monthNames = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN",
                                     "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
    private static let monthPattern = #"(?:Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|Jun(?:e)?|Jul(?:y)?|Aug(?:ust)?|Sep(?:t(?:ember)?)?|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?)"#
    private static let dates = try! NSRegularExpression(pattern:
        #"(?i)\b(?:\d{4}[-/.]\d{1,2}[-/.]\d{1,2}|\d{1,2}[-/.]\d{1,2}[-/.](?:\d{4}|\d{2})|\d{1,2}/\d{1,2}|\d{1,2}[- ]?\#(monthPattern)(?:[- ,]+\d{4})?|\#(monthPattern) +\d{1,2}(?:[, ]+\d{4})?)\b"#)
    private static let money = try! NSRegularExpression(pattern:
        #"(?i)(?<![\d.])(?:[+-]\s*|\(\s*)?(?:(?:\b(?:SGD|USD|INR|GBP|EUR|AUD|HKD|MYR|CAD|NZD|CHF)|[A-Z]?\$|[₹£€])\s*)?[+-]?(?:\d{1,3}(?:,\d{3})+|\d+)\.\d{2}(?!\d)(?:\s*(?:CR\b|DR\b|\)|-))?"#)

    private static func matches(_ regex: NSRegularExpression, _ text: String) -> [Range<String.Index>] {
        regex.matches(in: text, range: NSRange(text.startIndex..., in: text)).compactMap { Range($0.range, in: text) }
    }

    private static func date(_ text: Substring, closing: String? = nil, monthFirst: Bool) -> String? {
        let parts = text.uppercased().split { !$0.isLetter && !$0.isNumber }
        guard (2...3).contains(parts.count) else { return nil }
        if parts[0].count == 4, let year = Int(parts[0]), parts.count == 3,
           let month = Int(parts[1]), let day = Int(parts[2]) {
            return CivilDate.iso(year, month, day)
        }
        let first = monthNames.firstIndex(of: String(parts[0].prefix(3)))
        let second = monthNames.firstIndex(of: String(parts[1].prefix(3)))
        let swap = first != nil || (second == nil && monthFirst)
        guard let month = (first ?? second).map({ $0 + 1 }) ?? Int(parts[swap ? 0 : 1]),
              let day = Int(parts[swap ? 1 : 0]) else { return nil }
        if parts.count == 3, let year = Int(parts[2]) {
            return CivilDate.iso(year < 100 ? 2000 + year : year, month, day)
        }
        guard let closing, let year = Int(closing.prefix(4)), let lastMonth = Int(closing.dropFirst(5).prefix(2))
        else { return nil }
        return CivilDate.iso(month > lastMonth ? year - 1 : year, month, day)
    }

    // PDFKit can concatenate adjacent rows. A date after an amount starts a
    // new row, but a second date before the amount can be the posting date.
    private static func splitRows(_ raw: Substring) -> [String] {
        let line = raw.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        let dateRanges = matches(dates, line)
        guard dateRanges.count > 1 else { return [line] }
        var amounts = matches(money, line)[...]
        var rows = [String]()
        var start = line.startIndex
        for range in dateRanges.dropFirst() {
            guard let amount = amounts.first, amount.upperBound <= range.lowerBound else { continue }
            rows.append(String(line[start..<range.lowerBound]).trimmingCharacters(in: .whitespaces))
            start = range.lowerBound
            amounts = amounts.drop { $0.lowerBound < start }
        }
        rows.append(String(line[start...]))
        return rows
    }

    public static func parse(text: String, filename: String, id: String) -> ParseResult {
        let lines = text.split(whereSeparator: \.isNewline).flatMap(splitRows)
        // A card repayment in a current account must not identify the
        // statement as a credit card (or its payee as the issuing bank).
        let headerLines = lines.prefix(25).prefix { line in
            matches(dates, line).first?.lowerBound != line.startIndex || matches(money, line).isEmpty
        }
        let header = headerLines.joined(separator: "\n").uppercased()
        let bank = banks.first { header.range(of: "\\b\($0.uppercased())\\b", options: .regularExpression) != nil } ?? ""
        let monthFirst = ["Bank of America", "Chase", "Wells Fargo"].contains(bank) || header.contains("MM/DD")
        let kind: AccountKind
        if ["CREDIT CARD", "MINIMUM PAYMENT", "CARD STATEMENT", "CREDIT LIMIT"].contains(where: header.contains) {
            kind = .credit
        } else if ["SAVINGS", "CURRENT ACCOUNT", "CHECKING", "DEBIT CARD", "ACCOUNT STATEMENT",
                   "STATEMENT OF ACCOUNT", "WITHDRAWAL"].contains(where: header.contains) {
            kind = .debit
        } else {
            kind = .unknown
        }
        let currency = header.range(of: #"\b(SGD|USD|INR|GBP|EUR|AUD|HKD|MYR|CAD|NZD|CHF)\b"#,
                                    options: .regularExpression).map { String(header[$0]) }
            ?? (header.contains("S$") ? "SGD" : header.contains("₹") ? "INR" : "")
        var start: String?
        var end: String?
        for line in headerLines {
            let ranges = matches(dates, line)
            let values = ranges.compactMap { date(line[$0], monthFirst: monthFirst) }
            if values.count == 2, values[0] <= values[1], matches(money, line).isEmpty {
                start = values[0]
                end = values[1]
                break
            }
            if line.uppercased().contains("STATEMENT DATE") { end = values.first }
        }

        var entries: [Entry] = []
        var skipped = 0
        var inferred = 0
        var previousBalance: Int64?
        let hasBalance = header.contains("BALANCE")
        for line in lines {
            let upper = line.uppercased()
            let amounts = matches(money, line)
            if ["OPENING BALANCE", "BALANCE BROUGHT FORWARD", "BALANCE B/F"].contains(where: upper.contains) {
                if let last = amounts.last { previousBalance = magnitude(line[last]) }
                continue
            }
            guard let first = matches(dates, line).first, first.lowerBound == line.startIndex else { continue }
            if amounts.isEmpty && matches(dates, line).count == 2 { continue }
            if ["CLOSING BALANCE", "BALANCE C/F", "PREVIOUS BALANCE", "TOTAL DUE"].contains(where: upper.contains) {
                continue
            }
            guard let day = date(line[first], closing: end, monthFirst: monthFirst) else {
                if !amounts.isEmpty { skipped += 1 }
                continue
            }
            var rest = String(line[first.upperBound...]).trimmingCharacters(in: .whitespaces)
            if let next = matches(dates, rest).first, next.lowerBound == rest.startIndex,
               date(rest[next], closing: end, monthFirst: monthFirst) != nil {
                rest = String(rest[next.upperBound...]).trimmingCharacters(in: .whitespaces)
            }
            let fields = matches(money, rest)
            guard let field = fields.first, let value = magnitude(rest[field]), value > 0 else {
                if !amounts.isEmpty || !rest.isEmpty { skipped += 1 }
                previousBalance = nil
                continue
            }
            let detail = String(rest[..<field.lowerBound]).trimmingCharacters(in: .whitespaces)
            guard !detail.isEmpty else { skipped += 1; previousBalance = nil; continue }
            let token = rest[field].uppercased()
            let balance = hasBalance && fields.count > 1 ? magnitude(rest[fields.last!]) : nil
            let signed: Int64
            if token.contains("CR") || token.contains("+") {
                signed = value
            } else if token.contains("DR") || token.contains("-") || token.contains("(") {
                signed = -value
            } else if let previousBalance, let balance, abs(balance - previousBalance) == value {
                signed = balance - previousBalance
            } else {
                inferred += 1
                let incoming = ["SALARY", "PAYROLL", "REFUND", "DEPOSIT", "PAYMENT RECEIVED",
                                "PAYMENT THANK YOU", "INTEREST CREDIT", "CREDIT TRANSFER"]
                signed = incoming.contains(where: detail.uppercased().contains) ? value : -value
            }
            previousBalance = balance
            let repayment = kind == .credit && detail.uppercased().contains("PAYMENT RECEIVED")
            entries.append(Entry(date: day, detail: detail, cents: signed, category: repayment ? .transfer : nil))
        }
        var warnings = [String]()
        if start == nil || end == nil { warnings.append("Confirm the statement period.") }
        if inferred > 0 { warnings.append(inferred == 1 ? "Check the sign of one unsigned amount." : "Check the signs of \(inferred) unsigned amounts.") }
        if skipped > 0 { warnings.append(skipped == 1 ? "One possible row could not be read." : "\(skipped) possible rows could not be read.") }
        if entries.isEmpty { warnings.append("No transactions detected. Add rows or save the PDF only.") }
        let statement = Statement(id: id, filename: filename, bank: bank, kind: kind, currency: currency,
                                  start: start ?? entries.map(\.date).min() ?? end ?? "",
                                  end: end ?? entries.map(\.date).max() ?? "", entries: entries)
        return ParseResult(statement: statement, warnings: warnings)
    }

    private static func magnitude(_ token: Substring) -> Int64? {
        guard let amount = Int64(token.filter(\.isNumber)), amount <= 99_999_999_999_999 else { return nil }
        return amount
    }
}
