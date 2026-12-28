import OpenCFOStorage
import SwiftUI

@MainActor @Observable
final class ChatSession {
    struct Message: Identifiable {
        enum Kind { case question, answer, preview, notice, failure }
        let id = UUID()
        let kind: Kind
        let text: String
        var lines: [String] = []
        var steps: [String] = []
    }

    var draft = ""
    private(set) var messages: [Message] = []
    private(set) var steps: [String] = []
    private(set) var applying = false
    private var context: String?
    private var proposal: String?

    var waiting: Bool { messages.last?.kind == .question }
    var canApply: Bool { proposal != nil }

    func clear() {
        messages.removeAll()
        steps.removeAll()
        draft = ""
        context = nil
        proposal = nil
    }

    func invalidate() {
        context = nil
        steps.removeAll()
        if waiting || canApply {
            proposal = nil
            messages.append(Message(kind: .notice, text: "The ledger changed. Please ask again."))
        }
    }

    func send(_ text: String, using model: ChatModel, in library: Library) {
        let question = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !question.isEmpty, !waiting, !applying, library.ready, model == library.chatModel else { return }
        draft = ""
        proposal = nil
        let prompt = Message(kind: .question, text: question)
        messages.append(prompt)
        Task {
            // A clear, scope change or edit invalidates even an in-flight reply.
            guard messages.last?.id == prompt.id else { return }
            do {
                let reply = try await library.ask(question, context: context, using: model) { step in
                    guard messages.last?.id == prompt.id else { return }
                    steps.append(step)
                }
                guard messages.last?.id == prompt.id else { return }
                context = reply.context
                proposal = reply.proposal
                messages.append(Message(kind: canApply ? .preview : .answer, text: reply.text,
                                        lines: reply.lines, steps: steps))
            } catch {
                guard messages.last?.id == prompt.id else { return }
                // Never let “move those” target an answer preceding a failed turn.
                context = nil
                messages.append(Message(kind: .failure, text: error.localizedDescription))
            }
            steps.removeAll()
        }
    }

    func cancel(_ id: UUID) {
        guard canApply, messages.last?.id == id else { return }
        proposal = nil
        messages.append(Message(kind: .notice, text: "Canceled. No changes saved."))
    }

    func apply(_ id: UUID, in library: Library) {
        guard let proposal, messages.last?.id == id else { return }
        self.proposal = nil
        context = nil
        applying = true
        Task {
            defer { applying = false }
            do {
                let result = try await library.applyChat(proposal)
                guard messages.last?.id == id else { return }
                messages.append(Message(kind: .notice, text: result))
            } catch {
                guard messages.last?.id == id else { return }
                messages.append(Message(kind: .failure, text: error.localizedDescription))
            }
        }
    }
}

extension ChatModel {
    static let summaryDisclosure = """
        OpenAI may receive months, currency, counts, totals, category breakdowns and net worth balances. \
        Summaries exclude merchant names, transaction rows, PDF text and chat history.
        """

    var disclosure: String {
        switch provider {
        case .openai:
            return shareSummaries
                ? "OpenAI receives your question and may analyze summaries. Summaries exclude merchant names, transaction rows, PDF text and chat history."
                : "OpenAI receives only your current question. Tool results and chat history stay on this Mac."
        case .ollama:
            return "Ollama can analyze your question and local tool results, including matching transactions and PDF excerpts, on this Mac."
        case nil:
            return "Chat stays in memory on this Mac. Nothing is sent to an AI model."
        }
    }
}

extension Library {
    var chatStatus: String {
        switch chatModel.provider {
        case .openai: return "OpenAI · \(chatModel.model)"
        case .ollama: return "Ollama · \(chatModel.model)"
        case nil:
            if aiSettings?.selectedChatProvider == .openai, aiSettings?.openai.chat != "local" {
                return openAIMode == .paused ? "Built-in · OpenAI paused" : "Built-in · add key to use OpenAI"
            }
            return "Built-in · on this Mac"
        }
    }
}
