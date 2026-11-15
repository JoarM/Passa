import AppKit
import CoreImage
import CoreImage.CIFilterBuiltins
import PassaKit
import SwiftUI

/// "Pair with QR Code" and "Connect by address" (design canvas: "Windows:
/// show QR code, connect by address", in the Mac's layout).
struct PairSheet: View {
    @ObservedObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var address = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Pair with a QR code")
                .font(.title2.weight(.bold))
            Text("Scan this with Passa on your phone or tablet. The device that scans it trusts \(model.thisDeviceName) straight away, because you're standing right here.")
                .fixedSize(horizontal: false, vertical: true)
            Group {
                if let uri = model.pairingUri, let image = QRCode.image(uri) {
                    Image(nsImage: image)
                        .interpolation(.none)
                        .resizable()
                        .frame(width: 200, height: 200)
                        .padding(14)
                        .background(RoundedRectangle(cornerRadius: 12).fill(Color.white))
                        .accessibilityLabel("QR code for pairing with \(model.thisDeviceName)")
                } else {
                    Text("The QR code appears once Passa is connected to a network.")
                        .foregroundStyle(.secondary)
                        .frame(height: 120)
                }
            }
            .frame(maxWidth: .infinity)

            Divider()

            Text("Connect by address")
                .fontWeight(.semibold)
            Text("For when a device doesn't show up by itself. Its address is in Passa's settings on that device.")
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                TextField("192.168.1.37", text: $address)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit(connect)
                Button("Connect", action: connect)
                    .disabled(address.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            Text("Connecting doesn't trust the device. Passa asks before any files arrive, as usual.")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            HStack {
                Spacer()
                Button("Done") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(24)
        .frame(width: 420)
        .onAppear { model.refreshThisDevice() }
    }

    private func connect() {
        model.connect(address: address)
        if model.lastError == nil {
            dismiss()
        }
    }
}

enum QRCode {
    /// Black modules on white, sharp at any size (draw with `.interpolation(.none)`).
    static func image(_ text: String) -> NSImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let output = filter.outputImage else {
            return nil
        }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 8, y: 8))
        let rep = NSCIImageRep(ciImage: scaled)
        let image = NSImage(size: rep.size)
        image.addRepresentation(rep)
        return image
    }
}
