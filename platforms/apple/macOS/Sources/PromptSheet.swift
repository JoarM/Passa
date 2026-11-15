import PassaKit
import SwiftUI

/// An offer or a verification code, one at a time.
struct PromptSheet: View {
    @ObservedObject var model: AppModel
    let prompt: Prompt

    var body: some View {
        switch prompt {
        case let .offer(offer):
            OfferView(model: model, offer: offer)
        case let .verification(code):
            VerificationView(model: model, prompt: code)
        }
    }
}

/// The incoming offer (design canvas: "macOS: incoming offer").
struct OfferView: View {
    @ObservedObject var model: AppModel
    let offer: OfferPrompt

    private var savedTo: String {
        guard let folder = model.receiveFolder else {
            return ""
        }
        var text = "Saved to \(DeviceInfo.displayPath(folder))"
        if let free = DeviceInfo.freeSpace(at: folder), free > 0 {
            text += " · \(Format.size(UInt64(free))) free"
        }
        return text
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(alignment: .top, spacing: 14) {
                PassaMark().frame(width: 40, height: 40)
                VStack(alignment: .leading, spacing: 4) {
                    Text(offer.title)
                        .font(.title2.weight(.bold))
                        .fixedSize(horizontal: false, vertical: true)
                    Text(offer.detail)
                        .foregroundStyle(.secondary)
                }
            }
            if !offer.namesText.isEmpty {
                HStack {
                    Image(systemName: offer.names.count == 1 ? "doc" : "doc.on.doc")
                        .foregroundStyle(.secondary)
                    Text(offer.namesText)
                        .lineLimit(2)
                    Spacer(minLength: 8)
                    Text(Format.files(offer.fileCount))
                        .foregroundStyle(.secondary)
                }
                .padding(12)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.primary.opacity(0.05)))
            }
            if !savedTo.isEmpty {
                Text(savedTo)
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            HStack {
                if !offer.senderTrusted && !model.isTrusted(offer.senderId) {
                    Button("Trust \(offer.senderName)…") { model.trustFromOffer(offer) }
                }
                Spacer()
                Button("Decline") { model.respond(to: offer, accept: false) }
                    .keyboardShortcut(.cancelAction)
                Button("Accept") { model.respond(to: offer, accept: true) }
                    .keyboardShortcut(.defaultAction)
                    .buttonStyle(.primary)
            }
        }
        .padding(24)
        .frame(width: 460)
    }
}

/// Comparing verification codes (protocol.md §7.3).
struct VerificationView: View {
    @ObservedObject var model: AppModel
    let prompt: VerificationPrompt

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(prompt.requestedByPeer ? "\(prompt.deviceName) wants to trust this Mac" : "Trust \(prompt.deviceName)?")
                .font(.title2.weight(.bold))
            Text(prompt.requestedByPeer
                 ? "Check that \(prompt.deviceName) shows the same code, and answer there."
                 : "Check that both screens show the same code.")
                .fixedSize(horizontal: false, vertical: true)
            Text(prompt.groupedCode)
                .font(.system(size: 48, weight: .semibold, design: .rounded).monospacedDigit())
                .tracking(4)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 20)
                .background(RoundedRectangle(cornerRadius: 12).fill(Style.deviceTint))
                .accessibilityLabel(prompt.code.map(String.init).joined(separator: " "))
            if !prompt.requestedByPeer {
                Text("Does \(prompt.deviceName) show the same code?")
                    .fontWeight(.semibold)
                Text("Trusted devices can send to you without asking. You can remove trust at any time in Settings.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Spacer()
                if prompt.requestedByPeer {
                    Button("Close") { model.answerVerification(matched: false) }
                        .keyboardShortcut(.defaultAction)
                } else {
                    Button("No") { model.answerVerification(matched: false) }
                        .keyboardShortcut(.cancelAction)
                    Button("Yes, It Matches") { model.answerVerification(matched: true) }
                        .keyboardShortcut(.defaultAction)
                        .buttonStyle(.primary)
                }
            }
        }
        .padding(24)
        .frame(width: 420)
    }
}
