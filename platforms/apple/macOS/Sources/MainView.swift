import PassaCore
import PassaKit
import SwiftUI
import UniformTypeIdentifiers

/// The main window (design canvas: "macOS: sending"): devices in the
/// sidebar, the selected device on the right.
struct MainView: View {
    @ObservedObject var model: AppModel
    @State private var selection: String?
    @State private var showingPair = false

    private var selected: DeviceItem? {
        selection.flatMap { id in model.devices.first { $0.id == id } }
    }

    var body: some View {
        NavigationSplitView {
            Sidebar(model: model, selection: $selection)
                .navigationSplitViewColumnWidth(min: 200, ideal: 230, max: 320)
        } detail: {
            if let device = selected {
                DeviceDetailView(model: model, device: device)
            } else {
                NoSelectionView(model: model, showPair: { showingPair = true })
            }
        }
        .navigationTitle(selected?.name ?? "Passa")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    showingPair = true
                } label: {
                    Label("Pair with QR Code", systemImage: "qrcode")
                }
                .help("Show this Mac's QR code, or connect by address")
            }
        }
        .sheet(isPresented: $showingPair) {
            PairSheet(model: model)
        }
        .sheet(item: Binding(get: { model.currentPrompt }, set: { _ in })) { prompt in
            // Answered with the sheet's buttons; it can't be swiped away on the Mac.
            PromptSheet(model: model, prompt: prompt)
        }
        .alert("Passa", isPresented: Binding(get: { model.lastError != nil }, set: { if !$0 { model.lastError = nil } })) {
            Button("OK") { model.lastError = nil }
        } message: {
            Text(model.lastError ?? "")
        }
        .onAppear {
            if selection == nil {
                selection = model.devices.first?.id
            }
        }
        .onChange(of: model.devices.map(\.id)) { ids in
            // Pick the first device that turns up; let go of one that left.
            if let current = selection, !ids.contains(current) {
                selection = nil
            }
            if selection == nil {
                selection = ids.first
            }
        }
    }
}

struct Sidebar: View {
    @ObservedObject var model: AppModel
    @Binding var selection: String?

    var body: some View {
        List(selection: $selection) {
            Section("Nearby") {
                ForEach(model.devices) { device in
                    DeviceRow(device: device)
                        .onDrop(of: [.fileURL], isTargeted: nil) { providers in
                            Drop.paths(from: providers) { paths in
                                selection = device.id
                                model.send(to: device, paths: paths)
                            }
                        }
                }
                if model.devices.isEmpty {
                    Text("Looking for devices…")
                        .foregroundStyle(.secondary)
                }
            }
        }
        .listStyle(.sidebar)
        .safeAreaInset(edge: .bottom) {
            VStack(alignment: .leading, spacing: 4) {
                Divider().padding(.bottom, 6)
                HStack(spacing: 4) {
                    Text("This Mac:").foregroundStyle(.secondary)
                    Text(model.thisDeviceName).fontWeight(.semibold).lineLimit(1)
                }
                Text(model.receiving ? "Receiving is on" : "Receiving is off")
                    .foregroundStyle(.secondary)
            }
            .font(.callout)
            .padding(.horizontal, 16)
            .padding(.bottom, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

struct DeviceRow: View {
    let device: DeviceItem

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: Style.deviceSymbol(device.type))
                .foregroundStyle(Color.accentColor)
                .frame(width: 18)
            Text(device.name)
                .lineLimit(1)
            Spacer(minLength: 4)
            if device.isTrusted {
                Image(systemName: "checkmark.shield")
                    .foregroundStyle(Style.trusted)
                    .help("Trusted")
                    .accessibilityLabel("Trusted")
            } else if device.trust == .blocked {
                Image(systemName: "nosign")
                    .foregroundStyle(.secondary)
                    .help("Blocked")
                    .accessibilityLabel("Blocked")
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
    }
}

/// Nothing selected: usually because no device has turned up yet.
struct NoSelectionView: View {
    @ObservedObject var model: AppModel
    let showPair: () -> Void

    var body: some View {
        if model.devices.isEmpty {
            VStack(spacing: 14) {
                ProgressView()
                    .controlSize(.small)
                Text("Looking for devices")
                    .font(.title2.weight(.semibold))
                Text("Open Passa on your other device, on the same Wi-Fi or network as this Mac.")
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
                HStack {
                    Button("Pair with QR Code…", action: showPair)
                    Button("Local Network Settings…") { Style.openLocalNetworkSettings() }
                }
                Text("If nothing shows up, check that Passa is allowed in System Settings › Privacy & Security › Local Network.")
                    .font(.callout)
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
                    .padding(.top, 8)
                ReceivingOffBanner(model: model)
            }
            .padding(40)
            .frame(maxWidth: 480)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            VStack(spacing: 8) {
                Text("Choose a device to send files to")
                    .font(.title3)
                    .foregroundStyle(.secondary)
                if !model.transfers.isEmpty {
                    ScrollView {
                        VStack(spacing: 10) {
                            ForEach(model.transfers) { item in
                                TransferCard(model: model, item: item)
                            }
                        }
                        .padding(24)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

/// Design canvas: "macOS: receiving off".
struct ReceivingOffBanner: View {
    @ObservedObject var model: AppModel

    var body: some View {
        if !model.receiving {
            HStack(spacing: 12) {
                Image(systemName: "antenna.radiowaves.left.and.right.slash")
                    .foregroundStyle(.secondary)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Receiving is off").fontWeight(.semibold)
                    Text("Other devices can't see this Mac or send to it. You can still send.")
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 8)
                Button("Turn On") { model.setReceiving(true) }
            }
            .padding(14)
            .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.05)))
        }
    }
}
