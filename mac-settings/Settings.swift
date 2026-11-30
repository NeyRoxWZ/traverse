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
    @Published var pairCode = ""
    @Published var edge = "left"
    @Published var hold = 1.0
    @Published var theme = "system"
    @Published var running = false
    @Published var connected = false
    @Published var statusText = ""
    @Published var updateText = ""
    @Published var autostart = false
    @Published var screenAllowed = true
    @Published var otherCode = ""
    @Published var flash = ""
    @Published var pairMessage = ""
    @Published var pairError = false
    @Published var panicMods = 3
    @Published var panicKey = 0x29
    @Published var recording = false
    @Published var panicError = ""
    @Published var page: Page? = .general
    @Published var clipboard = true
    @Published var lockSync = true
    @Published var peerIP = ""
    @Published var exclude = ""
    @Published var localIP = ""
    @Published var enabled = true
    @Published var devices: [(id: String, os: String, paired: Bool, name: String)] = []
    @Published var pairMsg = ""
    @Published var blockFullscreen = true
    @Published var dropFiles = true
    @Published var dropLinks = true
    private var monitor: Any?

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
        pairCode = values["pair"] ?? ""
        edge = values["edge"] ?? "left"
        hold = Double(values["hold"] ?? "1") ?? 1
        theme = values["theme"] ?? "system"
        let panic = (values["panic"] ?? "3:41").split(separator: ":").compactMap { Int($0) }
        if panic.count == 2 { panicMods = panic[0]; panicKey = panic[1] }
        clipboard = (values["clipboard"] ?? "1") != "0"
        lockSync = (values["lock_sync"] ?? "1") != "0"
        peerIP = values["peer_ip"] ?? ""
        exclude = values["exclude"] ?? ""
        blockFullscreen = (values["block_fullscreen"] ?? "1") != "0"
        dropFiles = (values["drop_files"] ?? "1") != "0"
        dropLinks = (values["drop_links"] ?? "1") != "0"
    }

    func save(_ message: String) {
        values["name"] = name
        values["code"] = code
        values["pair"] = pairCode
        values["edge"] = edge
        values["hold"] = String(hold)
        values["theme"] = theme
        values["panic"] = "\(panicMods):\(panicKey)"
        values["clipboard"] = clipboard ? "1" : "0"
        values["lock_sync"] = lockSync ? "1" : "0"
        values["peer_ip"] = peerIP.trimmingCharacters(in: .whitespaces)
        values["exclude"] = exclude.trimmingCharacters(in: .whitespacesAndNewlines)
        values["block_fullscreen"] = blockFullscreen ? "1" : "0"
        values["drop_files"] = dropFiles ? "1" : "0"
        values["drop_links"] = dropLinks ? "1" : "0"
        let order = ["id", "name", "code", "pair", "edge", "hold", "theme", "panic", "enabled", "clipboard", "lock_sync", "peer_ip", "exclude", "block_fullscreen", "drop_files", "drop_links"]
        // Clés connues dans l'ordre, puis celles ajoutées par une version plus récente.
        let keys = order + values.keys.filter { !order.contains($0) }.sorted()
        let text = keys.compactMap { k in values[k].map { "\(k)=\($0)" } }.joined(separator: "\n") + "\n"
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
        var found: [(id: String, os: String, paired: Bool, name: String)] = []
        defer { devices = found }
        for line in reply.split(separator: "\n") {
            let parts = line.split(separator: "=", maxSplits: 1).map(String.init)
            guard parts.count == 2 else { continue }
            switch parts[0] {
            case "connected": connected = parts[1] == "1"
            case "text": statusText = parts[1]
            case "update": updateText = parts[1]
            case "autostart": autostart = parts[1] == "1"
            case "screen": screenAllowed = parts[1] == "1"
            case "ip": localIP = parts[1]
            case "enabled": enabled = parts[1] == "1"
            case "pairmsg": pairMsg = parts[1]
            case "device":
                let d = parts[1].split(separator: "|", maxSplits: 3).map(String.init)
                if d.count == 4 { found.append((id: d[0], os: d[1], paired: d[2] == "1", name: d[3])) }
            default: break
            }
        }
    }

    func savePeerIP() {
        let ip = peerIP.trimmingCharacters(in: .whitespaces)
        let parts = ip.split(separator: ".").compactMap { Int($0) }
        if ip.isEmpty || (parts.count == 4 && parts.allSatisfy { (0...255).contains($0) } && ip.split(separator: ".").count == 4) {
            peerIP = ip
            save("Adresse enregistrée")
        } else {
            show("Adresse invalide (ex. 192.168.1.20)")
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

    /// "1234abcd" → "1234-ABCD", 8 caractères max, tiret automatique.
    static func formatInput(_ s: String) -> String {
        let n = String(normalize(s).prefix(8))
        guard n.count > 4 else { return n }
        return String(n.prefix(4)) + "-" + String(n.dropFirst(4))
    }

    func forget() {
        pairCode = ""
        pairMessage = ""
        save("Appareil oublié")
    }

    static func display(_ s: String) -> String {
        let n = normalize(s)
        guard n.count == 8 else { return n }
        return String(n.prefix(4)) + "-" + String(n.suffix(4))
    }

    func pair() {
        let c = Model.normalize(otherCode)
        if c.count != 8 {
            pairError = true; pairMessage = "Erreur : le code fait 8 caractères (ex. ABCD-EFGH)."
        } else if c == Model.normalize(code) {
            pairError = true
            pairMessage = "Erreur : c'est le code de cet appareil. Tape celui affiché sur l'autre ordinateur."
        } else {
            pairCode = Model.display(c)
            otherCode = ""
            save("Code enregistré")
            pairError = false; pairMessage = "Code enregistré : connexion en cours…"
        }
    }

    // MARK: Touche panique

    var panicName: String { Model.shortcutName(panicMods, panicKey) }

    func startRecording() {
        recording = true
        panicError = ""
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] ev in
            self?.record(ev)
            return nil
        }
    }

    func stopRecording() {
        recording = false
        if let m = monitor { NSEvent.removeMonitor(m) }
        monitor = nil
    }

    private func record(_ ev: NSEvent) {
        let f = ev.modifierFlags
        var mods = 0
        if f.contains(.control) { mods |= 1 }
        if f.contains(.option) { mods |= 2 }
        if f.contains(.shift) { mods |= 4 }
        if f.contains(.command) { mods |= 8 }
        if ev.keyCode == 0x35 && mods == 0 { stopRecording(); return }
        guard let hid = Model.macToHid[Int(ev.keyCode)] else {
            panicError = "Erreur : cette touche n'est pas prise en charge."; return
        }
        guard mods != 0 else {
            panicError = "Erreur : ajoute au moins Ctrl, Option ou Maj à la combinaison."; return
        }
        panicMods = mods
        panicKey = hid
        stopRecording()
        save("Touche panique enregistrée")
    }

    func resetPanic() {
        panicMods = 3; panicKey = 0x29
        save("Touche panique réinitialisée")
    }

    /// keycode Mac → code HID (touches utilisables pour la touche panique).
    static let macToHid: [Int: Int] = {
        var m: [Int: Int] = [:]
        let letters: [Int] = [0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E,
                              0x2D, 0x1F, 0x23, 0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06]
        for (i, vk) in letters.enumerated() { m[vk] = 0x04 + i }
        let digits: [Int] = [0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19, 0x1D]
        for (i, vk) in digits.enumerated() { m[vk] = 0x1E + i }
        let fkeys: [Int] = [0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F]
        for (i, vk) in fkeys.enumerated() { m[vk] = 0x3A + i }
        let other: [Int: Int] = [0x35: 0x29, 0x31: 0x2C, 0x24: 0x28, 0x30: 0x2B, 0x33: 0x2A, 0x75: 0x4C,
                                 0x73: 0x4A, 0x77: 0x4D, 0x74: 0x4B, 0x79: 0x4E,
                                 0x7C: 0x4F, 0x7B: 0x50, 0x7D: 0x51, 0x7E: 0x52]
        m.merge(other) { a, _ in a }
        return m
    }()

    static func keyName(_ hid: Int) -> String {
        switch hid {
        case 0x04...0x1D: return String(UnicodeScalar(UInt8(65 + hid - 0x04)))
        case 0x1E...0x26: return String(hid - 0x1E + 1)
        case 0x27: return "0"
        case 0x28: return "Entrée"
        case 0x29: return "Échap"
        case 0x2A: return "Retour arrière"
        case 0x2B: return "Tab"
        case 0x2C: return "Espace"
        case 0x3A...0x45: return "F\(hid - 0x3A + 1)"
        case 0x4A: return "Début"
        case 0x4B: return "Page haut"
        case 0x4C: return "Suppr"
        case 0x4D: return "Fin"
        case 0x4E: return "Page bas"
        case 0x4F: return "→"
        case 0x50: return "←"
        case 0x51: return "↓"
        case 0x52: return "↑"
        default: return "Touche \(hid)"
        }
    }

    static func shortcutName(_ mods: Int, _ hid: Int) -> String {
        var parts: [String] = []
        if mods & 1 != 0 { parts.append("Ctrl") }
        if mods & 2 != 0 { parts.append("Option") }
        if mods & 4 != 0 { parts.append("Maj") }
        if mods & 8 != 0 { parts.append("Cmd") }
        parts.append(keyName(hid))
        return parts.joined(separator: " + ")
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

    var body: some View {
        NavigationSplitView {
            List(Page.allCases, selection: $m.page) { p in
                Label { Text(p.rawValue) } icon: { Tile(page: p) }
                    .tag(p)
            }
            .navigationSplitViewColumnWidth(min: 190, ideal: 210, max: 240)
        } detail: {
            detail(m.page ?? .general)
                .navigationTitle((m.page ?? .general).rawValue)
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
        // Champs avec un cadre visible : on voit tout de suite où écrire.
        .textFieldStyle(.roundedBorder)
    }

    var general: some View {
        Group {
            Section {
                Toggle(isOn: Binding(get: { m.enabled }, set: { on in
                    m.enabled = on
                    _ = control(on ? "enabled=1" : "enabled=0")
                    m.show(on ? "Traverse activé" : "Traverse en pause")
                })) {
                    Text("Traverse activé").font(.headline)
                    Text(m.enabled
                         ? "Souris, clavier, presse-papier… Le basculer ici le bascule aussi sur l'autre ordinateur."
                         : "En pause : on reste connecté mais plus rien ne passe d'un ordinateur à l'autre.")
                }
            }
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
                LabeledContent {
                    HStack(spacing: 8) {
                        TextField("", text: $m.name, prompt: Text("Nom"))
                            .frame(width: 220)
                            .onSubmit { m.save("Nom enregistré") }
                        Button("Enregistrer") { m.save("Nom enregistré") }
                    }
                } label: {
                    Text("Nom de cet appareil")
                    Text("Affiché sur l'autre ordinateur. Clique dans le champ pour le modifier.")
                }
            }
            Section {
                Toggle(isOn: Binding(get: { m.clipboard }, set: { m.clipboard = $0; m.save($0 ? "Presse-papier partagé activé" : "Presse-papier partagé désactivé") })) {
                    Text("Presse-papier partagé")
                    Text("Texte, images et fichiers copiés sur un ordinateur se collent sur l'autre.")
                }
                Toggle(isOn: Binding(get: { m.lockSync }, set: { m.lockSync = $0; m.save($0 ? "Synchronisation activée" : "Synchronisation désactivée") })) {
                    Text("Verrouillage et veille synchronisés")
                    Text("Verrouiller ou mettre en veille un ordinateur fait pareil sur l'autre.")
                }
                Toggle(isOn: Binding(get: { m.dropFiles }, set: { m.dropFiles = $0; m.save("Réglage enregistré") })) {
                    Text("Glisser des fichiers")
                    Text("Un fichier glissé contre le bord arrive dans Téléchargements sur l'autre ordinateur.")
                }
                Toggle(isOn: Binding(get: { m.dropLinks }, set: { m.dropLinks = $0; m.save("Réglage enregistré") })) {
                    Text("Glisser des liens")
                    Text("Un lien ou le cadenas de la barre d'adresse glissé contre le bord ouvre la page sur l'autre ordinateur.")
                }
            }
        }
    }

    var devices: some View {
        Group {
            Section {
                if m.devices.isEmpty {
                    LabeledContent {
                        ProgressView().controlSize(.small)
                    } label: {
                        Text("Recherche…")
                        Text("Lance Traverse sur l'autre ordinateur (même Wi-Fi ou même box).")
                    }
                }
                ForEach(m.devices, id: \.id) { d in
                    LabeledContent {
                        if d.paired {
                            Label("Connecté", systemImage: "checkmark.circle.fill").foregroundStyle(.green)
                        } else {
                            Button("Connecter") { _ = control("pair-request=\(d.id)") }
                                .buttonStyle(.borderedProminent)
                        }
                    } label: {
                        Label {
                            Text(d.name)
                            Text(d.paired ? d.os : "\(d.os) — clique sur Connecter, puis accepte sur cet ordinateur")
                        } icon: {
                            Image(systemName: d.os == "Mac" ? "laptopcomputer" : "pc")
                        }
                    }
                }
            } header: {
                Text("Ordinateurs avec Traverse sur ce réseau")
            } footer: {
                if !m.pairMsg.isEmpty { Text(m.pairMsg) }
            }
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
                        TextField("", text: Binding(get: { m.otherCode }, set: { m.otherCode = Model.formatInput($0); m.pairMessage = "" }), prompt: Text("ABCD-EFGH"))
                            .font(.system(.body, design: .monospaced))
                            .frame(width: 130)
                            .onSubmit { m.pair() }
                        Button("Appairer") { m.pair() }
                            .buttonStyle(.borderedProminent)
                    }
                } label: {
                    Text("Code de l'autre appareil")
                    if m.pairMessage.isEmpty {
                        Text(m.pairCode.isEmpty ? "Affiché dans ses réglages, onglet Appareils." : "Enregistré : \(Model.display(m.pairCode))")
                    } else {
                        Text(m.pairMessage).foregroundStyle(m.pairError ? Color.red : Color.secondary)
                    }
                }
                if !m.pairCode.isEmpty {
                    LabeledContent {
                        Button("Oublier") { m.forget() }
                    } label: {
                        Text("Oublier l'autre appareil")
                        Text("Il faudra retaper son code pour le reconnecter.")
                    }
                }
            }
            Section {
                LabeledContent {
                    HStack(spacing: 8) {
                        TextField("", text: $m.peerIP, prompt: Text("192.168.1.20"))
                            .font(.system(.body, design: .monospaced))
                            .frame(width: 150)
                            .onSubmit { m.savePeerIP() }
                        Button("Enregistrer") { m.savePeerIP() }
                    }
                } label: {
                    Text("Adresse IP de l'autre appareil")
                    Text(m.localIP.isEmpty ? "Facultatif, si les ordinateurs ne se trouvent pas tout seuls." : "Facultatif, si les ordinateurs ne se trouvent pas tout seuls. Ce Mac : \(m.localIP)")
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
                LabeledContent {
                    HStack(spacing: 10) {
                        Slider(value: $m.hold, in: 0.2...10, step: 0.1, onEditingChanged: { editing in
                            if !editing { m.save("Durée enregistrée") }
                        })
                        .frame(width: 200)
                        Text(String(format: "%.1f s", m.hold).replacingOccurrences(of: ".", with: ","))
                            .monospacedDigit()
                            .frame(width: 48, alignment: .trailing)
                    }
                } label: {
                    Text("Temps de poussée")
                    Text("Durée à forcer contre le bord avant de passer (0,2 à 10 s).")
                }
            }
            Section {
                LabeledContent {
                    if m.screenAllowed {
                        Text("Activé").foregroundStyle(.secondary)
                    } else {
                        Button("Autoriser") { _ = control("screen-permission") }
                    }
                } label: {
                    Text("Effet de déformation")
                    Text(m.screenAllowed
                         ? "L'écran se déforme au passage d'un ordinateur à l'autre."
                         : "Nécessite l'autorisation « Enregistrement de l'écran » pour Traverse. Sinon, une simple lueur s'affiche.")
                }
            }
            Section {
                LabeledContent {
                    HStack(spacing: 8) {
                        Text(m.recording ? "…" : m.panicName)
                        if !m.recording && (m.panicMods != 3 || m.panicKey != 0x29) {
                            Button("Par défaut") { m.resetPanic() }
                        }
                        Button(m.recording ? "Annuler" : "Modifier") {
                            if m.recording { m.stopRecording() } else { m.startRecording() }
                        }
                    }
                } label: {
                    Text("Touche panique")
                    if !m.panicError.isEmpty {
                        Text(m.panicError).foregroundStyle(Color.red)
                    } else if m.recording {
                        Text("Appuie sur la nouvelle combinaison… (Échap seul pour annuler)").foregroundStyle(Color.accentColor)
                    } else {
                        Text("Depuis n'importe quel clavier : chaque ordinateur reprend sa souris.")
                    }
                }
                LabeledContent {
                    EmptyView()
                } label: {
                    Text("Jeux")
                    Text("Désactivé quand une appli cache la souris.")
                }
            }
            Section {
                Toggle(isOn: Binding(get: { m.blockFullscreen }, set: { m.blockFullscreen = $0; m.save("Réglage enregistré") })) {
                    Text("Pas de passage en plein écran")
                    Text("Jeux (Roblox, Valorant…) et vidéos en plein écran : la souris ne change jamais d'ordinateur.")
                }
                LabeledContent {
                    HStack(spacing: 8) {
                        TextField("", text: $m.exclude, prompt: Text("valorant, photoshop"))
                            .frame(width: 220)
                            .onSubmit { m.save("Applis exclues enregistrées") }
                        Button("Enregistrer") { m.save("Applis exclues enregistrées") }
                    }
                } label: {
                    Text("Applis exclues")
                    Text("Jamais de passage quand l'une d'elles est au premier plan. Noms séparés par des virgules.")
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
