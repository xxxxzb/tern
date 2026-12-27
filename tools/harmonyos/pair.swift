import AppKit
import CoreImage.CIFilterBuiltins

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

guard CommandLine.arguments.count == 2, let link = readLine(),
      link.hasPrefix("tern://pair?"), let query = URLComponents(string: link)?.queryItems,
      query.contains(where: { $0.name == "key" && $0.value?.isEmpty == false }) else {
    fail("Open Connect from mobile in Tern and enable remote access first.")
}
let ip = CommandLine.arguments[1]
var address = in_addr()
guard inet_pton(AF_INET, ip, &address) == 1 else { fail("Expected the IPv4 address of the Mac.") }
let addresses = query.filter { $0.name == "addr" || $0.name == "alt" }
let present = addresses.contains { $0.value == "\(ip):8376" }
guard present || addresses.count < 4 else { fail("The pairing link already has four addresses.") }
let field = addresses.isEmpty ? "addr" : "alt"
let url = present ? link : link + "&\(field)=\(ip)%3A8376"
guard url.utf8.count <= 1024 else { fail("Pairing link too long.") }

let generator = CIFilter.qrCodeGenerator()
generator.message = Data(url.utf8)
generator.correctionLevel = "M"
guard let code = generator.outputImage else { fail("Cannot encode the pairing link.") }
let frame = code.extent.insetBy(dx: -4, dy: -4)
let background = CIImage(color: .white).cropped(to: frame)
let image = code.composited(over: background).transformed(by: .init(scaleX: 5, y: 5))
guard let pixels = CIContext().createCGImage(image, from: image.extent) else {
    fail("Cannot render the pairing code.")
}
let view = NSImageView(frame: NSRect(origin: .zero, size: image.extent.size))
view.image = NSImage(cgImage: pixels, size: image.extent.size)
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let alert = NSAlert()
alert.messageText = "Connect from mobile"
alert.informativeText = "Scan in Tern on your phone. Includes the Mac’s local address \(ip). Keep this one-time code private."
alert.accessoryView = view
alert.addButton(withTitle: "Close")
app.activate()
alert.runModal()
