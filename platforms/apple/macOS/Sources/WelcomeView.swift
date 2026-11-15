import PassaKit
import SwiftUI

/// The first run (design canvas: "macOS: first run"): explains the Local
/// Network permission before macOS asks, so people know to choose Allow.
struct WelcomeView: View {
    @ObservedObject var model: AppModel
    @EnvironmentObject private var controller: AppController
    @State private var editingName = false
    @State private var name = ""

    var body: some View {
        VStack(spacing: 20) {
            PassaMark()
                .frame(width: 72, height: 72)
            VStack(spacing: 8) {
                Text("Welcome to Passa")
                    .font(.largeTitle.weight(.bold))
                Text("Send files to your other devices on the same network. No account, and nothing goes through the internet.")
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack(alignment: .top, spacing: 12) {
                Image(systemName: "network")
                    .font(.title2)
                    .foregroundStyle(Color.accentColor)
                VStack(alignment: .leading, spacing: 4) {
                    Text("Next, macOS asks about your local network.")
                        .fontWeight(.semibold)
                    Text("Choose Allow, so Passa can find your other devices and they can find this Mac.")
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
            }
            .padding(16)
            .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.05)))

            Button {
                if editingName {
                    model.rename(name)
                }
                controller.finishFirstRun()
            } label: {
                Text("Continue").frame(minWidth: 120)
            }
            .buttonStyle(.primaryLarge)
            .keyboardShortcut(.defaultAction)

            if editingName {
                HStack {
                    Text("This Mac appears as")
                    TextField("Device name", text: $name)
                        .textFieldStyle(.roundedBorder)
                        .frame(width: 200)
                        .onSubmit { model.rename(name) }
                }
                .foregroundStyle(.secondary)
            } else {
                HStack(spacing: 4) {
                    Text("This Mac appears as")
                    Text(model.thisDeviceName).fontWeight(.semibold).foregroundStyle(.primary)
                    Text("·")
                    Button("Change") {
                        name = model.thisDeviceName
                        editingName = true
                    }
                    .buttonStyle(.link)
                }
                .foregroundStyle(.secondary)
            }
        }
        .padding(40)
        .frame(maxWidth: 520)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
