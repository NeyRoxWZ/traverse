// Dessine le fond de la fenêtre du .dmg : « Glisse Traverse dans Applications ».
// Usage : dmg-background <sortie.png> <échelle 1|2>
import AppKit

let args = CommandLine.arguments
let out = args.count > 1 ? args[1] : "dmg-bg.png"
let scale = CGFloat(Double(args.count > 2 ? args[2] : "1") ?? 1)
let W: CGFloat = 660, H: CGFloat = 400

let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(W * scale), pixelsHigh: Int(H * scale), bitsPerSample: 8,
                           samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
rep.size = NSSize(width: W, height: H)
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
let ctx = NSGraphicsContext.current!.cgContext

// Coordonnées « comme Finder » : origine en haut à gauche.
ctx.translateBy(x: 0, y: H)
ctx.scaleBy(x: 1, y: -1)

// Fond clair, très légèrement teinté.
let bg = NSGradient(colors: [NSColor(srgbRed: 0.985, green: 0.983, blue: 1.0, alpha: 1),
                             NSColor(srgbRed: 0.945, green: 0.940, blue: 0.985, alpha: 1)])!
bg.draw(in: NSRect(x: 0, y: 0, width: W, height: H), angle: 90)

// Deux halos doux derrière les icônes.
func halo(_ x: CGFloat, _ y: CGFloat, _ c: NSColor) {
    let g = NSGradient(colors: [c.withAlphaComponent(0.20), c.withAlphaComponent(0)])!
    g.draw(fromCenter: NSPoint(x: x, y: y), radius: 0, toCenter: NSPoint(x: x, y: y), radius: 120, options: [])
}
halo(170, 205, NSColor(srgbRed: 0.48, green: 0.24, blue: 0.96, alpha: 1))
halo(490, 205, NSColor(srgbRed: 0.04, green: 0.42, blue: 1.0, alpha: 1))

// Flèche en pointillés, légèrement courbée, de Traverse vers Applications.
let path = NSBezierPath()
path.move(to: NSPoint(x: 252, y: 200))
path.curve(to: NSPoint(x: 400, y: 200), controlPoint1: NSPoint(x: 300, y: 170), controlPoint2: NSPoint(x: 352, y: 170))
path.lineWidth = 3
path.lineCapStyle = .round
path.setLineDash([0.1, 9], count: 2, phase: 0)
NSColor(srgbRed: 0.36, green: 0.30, blue: 0.98, alpha: 0.85).setStroke()
path.stroke()
let head = NSBezierPath()
head.move(to: NSPoint(x: 392, y: 186))
head.line(to: NSPoint(x: 404, y: 201))
head.line(to: NSPoint(x: 388, y: 208))
head.lineWidth = 3
head.lineCapStyle = .round
head.lineJoinStyle = .round
head.stroke()

// Textes (le contexte est retourné : on dessine le texte dans un repère normal).
func text(_ s: String, size: CGFloat, weight: NSFont.Weight, color: NSColor, y: CGFloat) {
    let para = NSMutableParagraphStyle()
    para.alignment = .center
    let attrs: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: color, .paragraphStyle: para, .kern: -0.2]
    ctx.saveGState()
    ctx.translateBy(x: 0, y: H)
    ctx.scaleBy(x: 1, y: -1)
    NSAttributedString(string: s, attributes: attrs).draw(in: NSRect(x: 0, y: H - y - size * 1.4, width: W, height: size * 1.6))
    ctx.restoreGState()
}
text("Glisse Traverse dans Applications", size: 20, weight: .semibold, color: NSColor(srgbRed: 0.11, green: 0.11, blue: 0.12, alpha: 1), y: 44)
text("Drag Traverse to Applications", size: 13, weight: .regular, color: NSColor(srgbRed: 0.43, green: 0.43, blue: 0.45, alpha: 1), y: 76)
text("Ensuite, ouvre Traverse depuis Applications.", size: 12, weight: .regular, color: NSColor(srgbRed: 0.43, green: 0.43, blue: 0.45, alpha: 1), y: 300)
text("neyroxwz.github.io/traverse", size: 11, weight: .medium, color: NSColor(srgbRed: 0.48, green: 0.24, blue: 0.96, alpha: 0.8), y: 320)

NSGraphicsContext.restoreGraphicsState()
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: out))
