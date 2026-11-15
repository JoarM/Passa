import PassaCore
import PassaKit
import SwiftUI

/// Passa › Settings… (the same settings as the Windows app's settings page).
struct SettingsView: View {
    @EnvironmentObject private var controller: AppController

    var body: some View {
        Group {
            if let model = controller.model {
                SettingsForm(model: model)
            } else {
                Text(controller.startupError ?? "Passa is starting…")
                    .foregroundStyle(.secondary)
                    .padding(40)
            }
        }
        .frame(width: 520)
        .frame(minHeight: 420)
    }
}

private struct SettingsForm: View {
    @ObservedObject var model: AppModel
    @EnvironmentObject private var controller: AppController
    @State private var name = ""

    var body: some View {
        Form {
            Section {
                TextField("Device name", text: $name)
                    .onSubmit { model.rename(name) }
                Text("What others see in their device list")
                    .font(.callout)
                    .foregroundStyle(.secondary)

                Toggle(isOn: Binding(get: { model.receiving }, set: { model.setReceiving($0) })) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Receiving")
                        Text("When off, Passa isn't visible on the network and nobody can send to you")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                }

                LabeledContent {
                    HStack {
                        if controller.state.receiveFolderBookmark != nil {
                            Button("Use Downloads") { controller.useDefaultReceiveFolder() }
                        }
                        Button("Change…") { controller.chooseReceiveFolder() }
                    }
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Receive folder")
                        Text(model.receiveFolder.map(DeviceInfo.displayPath) ?? "Not set")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                }

                LabeledContent {
                    Text(model.fingerprint)
                        .font(.system(.body, design: .monospaced))
                        .textSelection(.enabled)
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Identity")
                        Text("Others can check this when they trust you")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                }
            } header: {
                Text("This Mac")
            }

            Section {
                if model.trustedDevices.isEmpty {
                    Text("No trusted or blocked devices yet.")
                        .foregroundStyle(.secondary)
                }
                ForEach(model.trustedDevices) { device in
                    HStack(spacing: 12) {
                        Image(systemName: device.isBlocked ? "nosign" : "checkmark.shield")
                            .foregroundStyle(device.isBlocked ? Color.secondary : Style.trusted)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(device.name)
                            Text(device.detail)
                                .font(.callout)
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        Spacer(minLength: 8)
                        Button(device.isBlocked ? "Unblock" : "Remove") { model.untrust(device.id) }
                    }
                }
            } header: {
                Text("Trusted and blocked devices")
            } footer: {
                Text("Trusted devices can send to this Mac without asking. Offers from blocked devices are declined without asking you.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }

            Section {
                Text("Passa \(DeviceInfo.appVersion) · Core \(coreVersion())")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
        }
        .formStyle(.grouped)
        .onAppear { name = model.thisDeviceName }
        .onDisappear { model.rename(name) }
    }
}
