#!/usr/bin/env swift
// Draws the DMG window background from the company logo, at 1x and 2x.
// Run from the repository root after changing it; the PNGs are committed so builds need not.
//
// Layout must agree with script/dmg-settings.py: the app and the Applications folder are
// centred at (170, 240) and (490, 240), measured from the top left.
import AppKit

let folder = URL(fileURLWithPath: "crates/desktop/assets/dmg")
guard let logo = NSImage(contentsOf: folder.appendingPathComponent("company-logo.png")) else {
    fatalError("run from the repository root: company-logo.png not found")
}
// Taller than the window, so no edge of the picture shows whatever the title bar takes.
let size = NSSize(width: 660, height: 460)

func draw() {
    NSGradient(
        starting: NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 1),
        ending: NSColor(srgbRed: 0.91, green: 0.925, blue: 0.95, alpha: 1)
    )!.draw(in: NSRect(origin: .zero, size: size), angle: 90)

    let logoWidth: CGFloat = 300
    let logoHeight = logoWidth * logo.size.height / logo.size.width
    logo.draw(
        in: NSRect(x: (size.width - logoWidth) / 2, y: 28, width: logoWidth, height: logoHeight),
        from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)

    let arrow = NSBezierPath()
    arrow.move(to: NSPoint(x: 272, y: 240))
    arrow.line(to: NSPoint(x: 386, y: 240))
    arrow.move(to: NSPoint(x: 364, y: 222))
    arrow.line(to: NSPoint(x: 388, y: 240))
    arrow.line(to: NSPoint(x: 364, y: 258))
    arrow.lineWidth = 7
    arrow.lineCapStyle = .round
    arrow.lineJoinStyle = .round
    NSColor(srgbRed: 0.055, green: 0.118, blue: 0.624, alpha: 0.85).setStroke()
    arrow.stroke()

    let caption = "Drag VASSL Tools into Applications to install" as NSString
    let attributes: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 13),
        .foregroundColor: NSColor(srgbRed: 0.33, green: 0.35, blue: 0.4, alpha: 1),
    ]
    let width = caption.size(withAttributes: attributes).width
    caption.draw(at: NSPoint(x: (size.width - width) / 2, y: 356), withAttributes: attributes)
}

for (scale, name) in [(1, "background.png"), (2, "background@2x.png")] {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: Int(size.width) * scale,
        pixelsHigh: Int(size.height) * scale, bitsPerSample: 8, samplesPerPixel: 4,
        hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0,
        bitsPerPixel: 0)!
    // The point size sets the DPI, which is how Finder tells the 2x image from the 1x one.
    rep.size = size
    let context = NSGraphicsContext(bitmapImageRep: rep)!.cgContext
    context.translateBy(x: 0, y: size.height)
    context.scaleBy(x: 1, y: -1)
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
    draw()
    let png = rep.representation(using: .png, properties: [:])!
    try! png.write(to: folder.appendingPathComponent(name))
    print("wrote \(name)")
}
