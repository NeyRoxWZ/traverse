// Réglages Traverse pour macOS — SwiftUI, présentation identique aux Réglages Système
// (barre latérale à tuiles colorées + formulaires groupés). Parle à l'appli en
// arrière-plan via 127.0.0.1:24843 et partage son fichier config.txt.

import SwiftUI
import AppKit
import Darwin

// MARK: - Canal de contrôle (UDP local)

func control(_ command: String, wantReply: Bool = false) -> String? {
    let fd = socket(AF_INET, SOCK_DGRAM, 0)
    guard fd >= 0 else { return nil }
    defer { close(fd) }
    var tv = timeval(tv_sec: 0, tv_usec: 400_000)
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
    var addr = sockaddr_in()
    addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
    addr.sin_family = sa_family_t(AF_INET)
    addr.sin_port = in_port_t(24843).bigEndian
    addr.sin_addr.s_addr = inet_addr("127.0.0.1")
    let bytes = Array(command.utf8)
    let sent = withUnsafePointer(to: &addr) { ptr in
        ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            sendto(fd, bytes, bytes.count, 0, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
        }
    }
    guard sent >= 0, wantReply else { return sent >= 0 ? "" : nil }
    var buf = [UInt8](repeating: 0, count: 2048)
    let n = recv(fd, &buf, buf.count, 0)
    guard n > 0 else { return nil }
    return String(decoding: buf[0..<n], as: UTF8.self)
}

// MARK: - Modèle

final class Model: ObservableObject {
    @Published var name = ""
    @Published var code = ""
    @Published var edge = "left"
    @Published var hold = 1.0
    @Published var theme = "system"
    @Published var running = false
    @Published var connected = false
    @Published var statusText = ""
    @Published var updateText = ""
    @Published var autostart = false
    @Published var otherCode = ""
    @Published var flash = ""

    private var values: [String: String] = [:]
    private var timer: Timer?

    let configURL = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Application Support/Traverse/config.txt")

    init() {
        load()
        poll()
        timer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in self?.poll() }
    }

    func load() {
        guard let text = try? String(contentsOf: configURL, encoding: .utf8) else { return }
        for line in text.split(separator: "\n") {
            let parts = line.split(separator: "=", maxSplits: 1).map(String.init)
            if parts.count == 2 { values[parts[0]] = parts[1] }
        }
        name = values["name"] ?? ""
        code = values["code"] ?? ""
        edge = values["edge"] ?? "left"
        hold = Double(values["hold"] ?? "1") ?? 1
        theme = values["theme"] ?? "system"
    }

    func save(_ message: String) {
        values["name"] = name
        values["code"] = code
        values["edge"] = edge
        values["hold"] = String(hold)
        values["theme"] = theme
        let order = ["id", "name", "code", "edge", "hold", "theme"]
        let text = order.compactMap { k in values[k].map { "\(k)=\($0)" } }.joined(separator: "\n") + "\n"
        try? FileManager.default.createDirectory(at: configURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? text.write(to: configURL, atomically: true, encoding: .utf8)
        _ = control("reload")
        show(message)
    }

    func poll() {
        guard let reply = control("status", wantReply: true) else {
            running = false
            return
        }
        running = true
        for line in reply.split(separator: "\n") {
            let parts = line.split(separator: "=", maxSplits: 1).map(String.init)
            guard parts.count == 2 else { continue }
            switch parts[0] {
            case "connected": connected = parts[1] == "1"
            case "text": statusText = parts[1]
            case "update": updateText = parts[1]
            case "autostart": autostart = parts[1] == "1"
            default: break
            }
        }
    }

    func show(_ message: String) {
        flash = message
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
            if self?.flash == message { self?.flash = "" }
        }
    }

    static func normalize(_ s: String) -> String {
        s.uppercased().filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
    }

    static func display(_ s: String) -> String {
        let n = normalize(s)
        guard n.count == 8 else { return n }
        return String(n.prefix(4)) + "-" + String(n.suffix(4))
    }

    func pair() {
        let c = Model.normalize(otherCode)
        guard c.count >= 4 else { show("Code trop court"); return }
        code = Model.display(c)
        otherCode = ""
        save("Code enregistré : connexion en cours…")
    }

    func regenerate() {
        let alphabet = Array("ABCDEFGHJKMNPQRSTUVWXYZ23456789")
        var raw = ""
        for _ in 0..<8 { raw.append(alphabet[Int.random(in: 0..<alphabet.count)]) }
        code = Model.display(raw)
        save("Nouveau code généré")
    }

    func setAutostart(_ on: Bool) {
        _ = control(on ? "autostart=1" : "autostart=0")
        autostart = on
    }
}

// MARK: - Pages

enum Page: String, CaseIterable, Identifiable {
    case general = "Général"
    case devices = "Appareils"
    case passage = "Passage"
    case update = "Mise à jour"
    case about = "À propos"

    var id: Self { self }

    var symbol: String {
        switch self {
        case .general: return "gearshape.fill"
        case .devices: return "laptopcomputer.and.iphone"
        case .passage: return "arrow.right.to.line"
        case .update: return "arrow.down.circle.fill"
        case .about: return "info.circle.fill"
        }
    }

    var tint: Color {
        switch self {
        case .general: return .gray
        case .devices: return .blue
        case .passage: return .green
        case .update: return .indigo
        case .about: return Color(white: 0.45)
        }
    }
}

/// Tuile colorée façon Réglages Système.
struct Tile: View {
    let page: Page
    var body: some View {
        Image(systemName: page.symbol)
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: 22, height: 22)
            .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(page.tint.gradient))
    }
}

struct ContentView: View {
    @EnvironmentObject var m: Model
    @State private var page: Page? = .general

    var body: some View {
        NavigationSplitView {
            List(Page.allCases, selection: $page) { p in
                Label { Text(p.rawValue) } icon: { Tile(page: p) }
                    .tag(p)
            }
            .navigationSplitViewColumnWidth(min: 190, ideal: 210, max: 240)
        } detail: {
            detail(page ?? .general)
                .navigationTitle((page ?? .general).rawValue)
        }
        .preferredColorScheme(m.theme == "dark" ? .dark : (m.theme == "light" ? .light : nil))
    }

    @ViewBuilder
    func detail(_ p: Page) -> some View {
        Form {
            if !m.running {
                Section {
                    LabeledContent("Traverse n'est pas lancé") {
                        Button("Lancer") {
                            NSWorkspace.shared.open(URL(fileURLWithPath: "/Applications/Traverse.app"))
                        }
                    }
                }
            }
            switch p {
            case .general: general
            case .devices: devices
            case .passage: passage
            case .update: update
            case .about: about
            }
            if !m.flash.isEmpty {
                Section { Text(m.flash).foregroundStyle(.secondary) }
            }
        }
        .formStyle(.grouped)
    }

    var general: some View {
        Group {
            Section {
                Picker("Apparence", selection: Binding(get: { m.theme }, set: { m.theme = $0; m.save("Apparence enregistrée") })) {
                    Text("Système").tag("system")
                    Text("Clair").tag("light")
                    Text("Sombre").tag("dark")
                }
                .pickerStyle(.segmented)
                Toggle(isOn: Binding(get: { m.autostart }, set: { m.setAutostart($0) })) {
                    Text("Ouvrir à la connexion")
                    Text("Traverse démarre avec le Mac.")
                }
            }
            Section {
                TextField("Nom de cet appareil", text: $m.name)
                    .onSubmit { m.save("Nom enregistré") }
            } footer: {
                Text("Affiché sur l'autre ordinateur.")
            }
        }
    }

    var devices: some View {
        Group {
            Section {
                LabeledContent("État") {
                    HStack(spacing: 6) {
                        Circle().fill(m.connected ? Color.green : Color.secondary).frame(width: 8, height: 8)
                        Text(m.statusText.isEmpty ? "—" : m.statusText).foregroundStyle(.secondary)
                    }
                }
            }
            Section {
                LabeledContent {
                    HStack(spacing: 10) {
                        Text(Model.display(m.code))
                            .font(.system(.title3, design: .monospaced).weight(.medium))
                            .textSelection(.enabled)
                        Button("Copier") {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(Model.display(m.code), forType: .string)
                            m.show("Code copié")
                        }
                    }
                } label: {
                    Text("Code de cet appareil")
                    Text("À taper sur l'autre ordinateur.")
                }
                LabeledContent {
                    Button("Générer") { m.regenerate() }
                } label: {
                    Text("Nouveau code")
                    Text("Les appareils déjà appairés devront retaper le code.")
                }
            }
            Section {
                LabeledContent {
                    HStack {
                        TextField("", text: $m.otherCode, prompt: Text("ABCD-EFGH"))
                            .font(.system(.body, design: .monospaced))
                            .frame(width: 130)
                            .onSubmit { m.pair() }
                        Button("Appairer") { m.pair() }
                            .buttonStyle(.borderedProminent)
                    }
                } label: {
                    Text("Code de l'autre appareil")
                    Text("Affiché dans ses réglages, onglet Appareils.")
                }
            }
        }
    }

    var passage: some View {
        Group {
            Section {
                Picker("Côté de l'autre écran", selection: Binding(get: { m.edge }, set: { m.edge = $0; m.save("Côté enregistré") })) {
                    Text("Gauche").tag("left")
                    Text("Droite").tag("right")
                    Text("Haut").tag("top")
                    Text("Bas").tag("bottom")
                }
                .pickerStyle(.segmented)
                Picker(selection: Binding(get: { m.hold }, set: { m.hold = $0; m.save("Durée enregistrée") })) {
                    Text("0,5 s").tag(0.5)
                    Text("1 s").tag(1.0)
                    Text("1,5 s").tag(1.5)
                    Text("2 s").tag(2.0)
                    Text("3 s").tag(3.0)
                } label: {
                    Text("Temps de poussée")
                    Text("Durée à forcer contre le bord avant de passer.")
                }
                .pickerStyle(.segmented)
            }
            Section {
                LabeledContent {
                    Text("Ctrl + Option + Échap").foregroundStyle(.secondary)
                } label: {
                    Text("Touche panique")
                    Text("Rend la main à l'ordinateur où tu es.")
                }
                LabeledContent {
                    EmptyView()
                } label: {
                    Text("Jeux")
                    Text("Désactivé quand une appli cache la souris.")
                }
            }
        }
    }

    var update: some View {
        Section {
            LabeledContent("Version installée", value: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "—")
            LabeledContent {
                Button("Rechercher") { _ = control("update") }
            } label: {
                Text("Mises à jour automatiques")
                Text(m.updateText.isEmpty ? "Vérifiées toutes les 6 heures." : m.updateText)
            }
        }
    }

    var about: some View {
        Section {
            VStack(alignment: .leading, spacing: 6) {
                Text("Traverse").font(.title3.weight(.semibold))
                Text("Une souris et un clavier pour plusieurs ordinateurs. Pousse la souris contre le bord choisi : elle passe sur l'autre écran.")
                    .foregroundStyle(.secondary)
            }
            .padding(.vertical, 4)
        }
    }
}

// MARK: - Application

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
}

@main
struct TraverseSettingsApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var delegate
    @StateObject private var model = Model()

    var body: some Scene {
        Window("Réglages Traverse", id: "settings") {
            ContentView()
                .environmentObject(model)
                .frame(minWidth: 700, minHeight: 460)
        }
        .windowResizability(.contentMinSize)
    }
}
