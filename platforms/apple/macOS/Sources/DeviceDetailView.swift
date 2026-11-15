import AppKit
import PassaCore
import PassaKit
import SwiftUI
import UniformTypeIdentifiers

/// The selected device: its transfers and a drop area (design canvas:
/// "macOS: sending").
struct DeviceDetailView: View {
    @ObservedObject var model: AppModel
    let device: DeviceItem
    @State private var dropTargeted = false

    var body: some View {
        let transfers = model.deviceTransfers(device.id)
        VStack(alignment: .leading, spacing: 18) {
            header
            ReceivingOffBanner(model: model)
            // Only the latest few, so the drop area keeps its room.
            ForEach(transfers.prefix(3)) { item in
                TransferCard(model: model, item: item)
            }
            dropArea(more: !transfers.isEmpty)
        }
        .padding(.horizontal, 28)
        .padding(.vertical, 24)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private var header: some View {
        HStack(spacing: 14) {
            DeviceIcon(type: device.type, size: 52)
            VStack(alignment: .leading, spacing: 2) {
                Text(device.name)
                    .font(.title.weight(.bold))
                    .lineLimit(1)
                Text(device.isTrusted
                     ? "Trusted · \(Format.deviceType(device.type)) · \(device.shortFingerprint)"
                     : device.subtitle)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Menu {
                if device.isTrusted {
                    Button("Remove Trust") { model.untrust(device.id) }
                } else {
                    Button("Trust \(device.name)…") { model.trust(device.id) }
                }
                Divider()
                if device.trust == .blocked {
                    Button("Unblock") { model.untrust(device.id) }
                } else {
                    Button("Block \(device.name)") { model.block(device.id) }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("Trust or block this device")
            .accessibilityLabel("Device options")
        }
    }

    private func dropArea(more: Bool) -> some View {
        VStack(spacing: 10) {
            Image(systemName: "square.and.arrow.up")
                .font(.system(size: 26))
                .foregroundStyle(.secondary)
            Text(more ? "Drop more files here to send them to \(device.name)" : "Drop files here to send them to \(device.name)")
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            Button("Choose Files…") {
                let paths = Drop.choose(sendingTo: device.name)
                if !paths.isEmpty {
                    model.send(to: device, paths: paths)
                }
            }
            .buttonStyle(.primary)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(dropTargeted ? Color.accentColor : Color.secondary.opacity(0.4),
                              style: StrokeStyle(lineWidth: 2, dash: [6, 5]))
                .background(RoundedRectangle(cornerRadius: 12).fill(dropTargeted ? Style.deviceTint : Color.clear))
        )
        .onDrop(of: [.fileURL], isTargeted: $dropTargeted) { providers in
            Drop.paths(from: providers) { paths in
                model.send(to: device, paths: paths)
            }
        }
    }
}

/// One transfer, live while it runs (design canvas: "Every way a transfer ends").
struct TransferCard: View {
    @ObservedObject var model: AppModel
    @ObservedObject var item: TransferItem

    var body: some View {
        let symbol = Style.severitySymbol(item.severity, item.direction)
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: symbol.name)
                .font(.title2)
                .foregroundStyle(symbol.color)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 6) {
                Text(item.title)
                    .fontWeight(.semibold)
                if !item.detail.isEmpty {
                    Text(item.detail)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if item.isActive {
                    if let fraction = item.fraction {
                        ProgressView(value: fraction)
                            .accessibilityLabel(item.direction == .sending ? "Sending progress" : "Receiving progress")
                        Text(item.speedText.isEmpty ? item.progressText : "\(item.progressText) · \(item.speedText)")
                            .font(.callout.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                }
            }
            Spacer(minLength: 8)
            actions
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color.primary.opacity(0.05)))
    }

    @ViewBuilder private var actions: some View {
        if item.isActive {
            // An offer waiting for an answer is declined from its prompt instead.
            if item.fraction != nil || item.direction == .sending {
                Button("Cancel") { model.cancel(item) }
            }
        } else {
            switch item.followUp {
            case .showInFinder:
                if let folder = model.receiveFolder {
                    Button("Show in Finder") { NSWorkspace.shared.open(URL(fileURLWithPath: folder)) }
                }
            case .tryAgain:
                if !item.sentPaths.isEmpty {
                    Button("Try Again") { model.retry(item) }
                }
            case .networkHelp:
                Button("Local Network Settings…") { Style.openLocalNetworkSettings() }
            case .none:
                EmptyView()
            }
        }
    }
}
