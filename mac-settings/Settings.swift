// Réglages Traverse pour macOS — SwiftUI, présentation identique aux Réglages Système
// (barre latérale à tuiles colorées + formulaires groupés). Parle à l'appli en
// arrière-plan via 127.0.0.1:24843 et partage son fichier config.txt.

import SwiftUI
import AVFoundation
import AppKit
import UniformTypeIdentifiers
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
    var buf = [UInt8](repeating: 0, count: 16384)
    let n = recv(fd, &buf, buf.count, 0)
    guard n > 0 else { return nil }
    return String(decoding: buf[0..<n], as: UTF8.self)
}

// MARK: - Modèle

/// Sons du système (Glass en premier : celui par défaut).
func systemSounds() -> [(name: String, path: String)] {
    let dir = "/System/Library/Sounds"
    let files = (try? FileManager.default.contentsOfDirectory(atPath: dir)) ?? []
    var list: [(name: String, path: String)] = []
    for f in files where f.hasSuffix(".aiff") {
        list.append((name: String(f.dropLast(5)), path: dir + "/" + f))
    }
    list.sort { a, b in
        if (a.name == "Glass") != (b.name == "Glass") { return a.name == "Glass" }
        return a.name < b.name
    }
    return list
}

/// Un raccourci texte : mot-clé → texte.
struct Snip: Identifiable {
    let id = UUID()
    var key: String
    var text: String
}

let traverseConfigURL = FileManager.default.homeDirectoryForCurrentUser
    .appendingPathComponent("Library/Application Support/Traverse/config.txt")

final class Model: ObservableObject {
    @Published var name = ""
    @Published var code = ""
    /// Mes ordinateurs : bord, code, connecté, nom.
    @Published var peers: [(edge: String, code: String, online: Bool, name: String)] = []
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
    /// L'enregistrement en cours vise le raccourci « changer d'ordinateur » (sinon la touche panique).
    @Published var recordingSwitch = false
    @Published var switchOn = false
    @Published var locateMouse = true
    @Published var dropHere = true
    @Published var phoneApp = false
    @Published var camShare = false
    @Published var switchMods = 3
    @Published var switchKey = 0x4F
    @Published var panicError = ""
    @Published var page: Page? = .general
    /// Nouveautés après une mise à jour (titre, texte, page), lues dans news.txt.
    @Published var news: [(title: String, text: String, page: String)] = []

    var newsURL: URL { configURL.deletingLastPathComponent().appendingPathComponent("news.txt") }

    func loadNews() {
        let text = (try? String(contentsOf: newsURL, encoding: .utf8)) ?? ""
        var list: [(title: String, text: String, page: String)] = []
        for line in text.split(separator: "\n") {
            let p = line.split(separator: "\t", maxSplits: 2, omittingEmptySubsequences: false).map(String.init)
            if p.count >= 2 { list.append((title: p[0], text: p[1], page: p.count > 2 ? p[2] : "")) }
        }
        news = list
        if !list.isEmpty { page = .news }
    }

    /// Réglage à montrer (surligné un instant après « Régler »).
    @Published var focus: String?

    func goTo(_ target: Page, _ key: String?) {
        page = target
        guard let key else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { self.focus = key }
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { if self.focus == key { self.focus = nil } }
    }

    func dismissNews() {
        try? FileManager.default.removeItem(at: newsURL)
        news = []
        page = .general
    }
    @Published var clipboard = true
    @Published var lockSync = true
    @Published var peerIP = ""
    @Published var exclude = ""
    @Published var localIP = ""
    @Published var enabled = true
    @Published var devices: [(id: String, os: String, paired: Bool, name: String)] = []
    @Published var pairMsg = ""
    /// Ordinateurs d'une autre version : (nom, version, cet ordinateur est plus récent ?).
    @Published var outdated: [(name: String, version: String, newer: Bool)] = []
    @Published var blockFullscreen = true
    @Published var dropFiles = true
    @Published var dropLinks = true
    @Published var shortcuts = true
    @Published var neverSleep = false
    @Published var beta = false
    @Published var soundIn = "follow"
    @Published var soundShare = true
    @Published var micShare = true
    @Published var soundOutDev = ""
    @Published var micDev = ""
    @Published var soundMute = true
    @Published var pomoWork = 25
    @Published var pomoBreak = 5
    @Published var pomoSound = ""
    @Published var outDevs: [String] = []
    @Published var inDevs: [String] = []
    @Published var audioText = ""
    @Published var micInstalled = false
    @Published var themeSync = true
    @Published var gameMode = true
    @Published var sharedFolder = true
    @Published var snippetsOn = true
    @Published var snippetPrefix = ";"
    @Published var snippetTrigger = "space"
    /// Raccourcis texte (mot-clé, texte), lus dans snippets.txt.
    @Published var snips: [Snip] = []
    @Published var statsText = ""
    @Published var usageText = ""
    @Published var newProfile = ""

    /// Profils enregistrés (fichiers de profiles/), et celui appliqué en dernier.
    var profiles: [String] {
        let dir = configURL.deletingLastPathComponent().appendingPathComponent("profiles")
        let names = (try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []
        return names.filter { $0.hasSuffix(".txt") }.map { String($0.dropLast(4)) }.sorted { $0.lowercased() < $1.lowercased() }
    }
    var currentProfile: String {
        let f = configURL.deletingLastPathComponent().appendingPathComponent("profiles/.current")
        return ((try? String(contentsOf: f, encoding: .utf8)) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Commande de profil puis relecture (l'appli écrit les fichiers).
    func profileCommand(_ c: String) {
        _ = control(c)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) {
            self.load()
            self.objectWillChange.send()
        }
    }
    @Published var myBattery = ""
    /// Par code d'ordinateur : (batterie en texte, réveil possible).
    @Published var peerInfo: [String: (battery: String, wake: Bool)] = [:]
    /// Version plus récente trouvée (vide = aucune).
    @Published var avail = ""
    /// Installation lancée : l'écran d'attente reste affiché pendant le redémarrage.
    @Published var installingSince: Date?
    var installing: Bool { installingSince.map { Date().timeIntervalSince($0) < 120 } ?? false }
    @Published var dropDir = ""
    @Published var dropDirShown = ""
    @Published var setupDone = true
    @Published var accessAllowed = true
    @Published var lang = "auto"
    @Published var wizardStep = 0
    private var monitor: Any?

    private var values: [String: String] = [:]
    /// Lignes "peer=…" (ordinateurs appairés) : recopiées telles quelles, gérées par l'appli.
    private var peerLines: [String] = []
    private var timer: Timer?

    let configURL = traverseConfigURL

    init() {
        load()
        loadNews()
        poll()
        timer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in self?.poll() }
    }

    func load() {
        guard let text = try? String(contentsOf: configURL, encoding: .utf8) else { return }
        peerLines = []
        for line in text.split(separator: "\n") {
            let parts = line.split(separator: "=", maxSplits: 1).map(String.init)
            if parts.count == 2 && parts[0] == "peer" { peerLines.append(String(line)) }
            if parts.count == 2 && parts[0] != "peer" { values[parts[0]] = parts[1] }
        }
        name = values["name"] ?? ""
        code = values["code"] ?? ""

        hold = Double(values["hold"] ?? "1") ?? 1
        theme = values["theme"] ?? "system"
        let panic = (values["panic"] ?? "3:41").split(separator: ":").compactMap { Int($0) }
        if panic.count == 2 { panicMods = panic[0]; panicKey = panic[1] }
        switchOn = (values["switch"] ?? "0") == "1"
        locateMouse = (values["locate_mouse"] ?? "1") != "0"
        dropHere = (values["drop_here"] ?? "1") != "0"
        phoneApp = (values["phone_app"] ?? "0") == "1"
        camShare = (values["cam_share"] ?? "0") == "1"
        let sw = (values["switch_key"] ?? "3:79").split(separator: ":").compactMap { Int($0) }
        if sw.count == 2 { switchMods = sw[0]; switchKey = sw[1] }
        clipboard = (values["clipboard"] ?? "1") != "0"
        lockSync = (values["lock_sync"] ?? "1") != "0"
        peerIP = values["peer_ip"] ?? ""
        exclude = values["exclude"] ?? ""
        blockFullscreen = (values["block_fullscreen"] ?? "1") != "0"
        dropFiles = (values["drop_files"] ?? "1") != "0"
        dropLinks = (values["drop_links"] ?? "1") != "0"
        shortcuts = (values["shortcuts"] ?? "1") != "0"
        neverSleep = (values["never_sleep"] ?? "0") == "1"
        beta = (values["beta"] ?? "0") == "1"
        soundIn = values["sound_in"] ?? "follow"
        soundShare = (values["sound_share"] ?? "1") != "0"
        micShare = (values["mic_share"] ?? "1") != "0"
        soundOutDev = values["sound_out_dev"] ?? ""
        micDev = values["mic_dev"] ?? ""
        soundMute = (values["sound_mute"] ?? "1") != "0"
        pomoWork = Int(values["pomo_work"] ?? "25") ?? 25
        pomoBreak = Int(values["pomo_break"] ?? "5") ?? 5
        pomoSound = values["pomo_sound"] ?? ""
        themeSync = (values["theme_sync"] ?? "1") != "0"
        gameMode = (values["game_mode"] ?? "1") != "0"
        sharedFolder = (values["shared_folder"] ?? "1") != "0"
        snippetsOn = (values["snippets"] ?? "1") != "0"
        snippetPrefix = values["snippet_prefix"] ?? ";"
        snippetTrigger = values["snippet_trigger"] ?? "space"
        loadSnips()
        dropDir = values["drop_dir"] ?? ""
        let saved = (values["lang"] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        lang = saved.isEmpty ? "auto" : saved
        Translator.shared.setLang(lang)
    }

    func save(_ message: String) {
        values["name"] = name
        values["code"] = code
        // La liste des ordinateurs est gérée par l'appli (commandes peer-…), pas par ce fichier.
        for k in ["pair", "edge", "peer"] { values.removeValue(forKey: k) }
        values["hold"] = String(format: "%.1f", hold)
        values["theme"] = theme
        values["panic"] = "\(panicMods):\(panicKey)"
        values["switch"] = switchOn ? "1" : "0"
        values["locate_mouse"] = locateMouse ? "1" : "0"
        values["drop_here"] = dropHere ? "1" : "0"
        values["phone_app"] = phoneApp ? "1" : "0"
        values["cam_share"] = camShare ? "1" : "0"
        values["switch_key"] = "\(switchMods):\(switchKey)"
        values["clipboard"] = clipboard ? "1" : "0"
        values["lock_sync"] = lockSync ? "1" : "0"
        values["peer_ip"] = peerIP.trimmingCharacters(in: .whitespaces)
        values["exclude"] = exclude.trimmingCharacters(in: .whitespacesAndNewlines)
        values["block_fullscreen"] = blockFullscreen ? "1" : "0"
        values["drop_files"] = dropFiles ? "1" : "0"
        values["drop_links"] = dropLinks ? "1" : "0"
        values["shortcuts"] = shortcuts ? "1" : "0"
        values["never_sleep"] = neverSleep ? "1" : "0"
        values["beta"] = beta ? "1" : "0"
        values["sound_in"] = soundIn
        values["sound_share"] = soundShare ? "1" : "0"
        values["mic_share"] = micShare ? "1" : "0"
        values["sound_out_dev"] = soundOutDev
        values["mic_dev"] = micDev
        values["sound_mute"] = soundMute ? "1" : "0"
        values["pomo_work"] = String(pomoWork)
        values["pomo_break"] = String(pomoBreak)
        values["pomo_sound"] = pomoSound
        values["theme_sync"] = themeSync ? "1" : "0"
        values["game_mode"] = gameMode ? "1" : "0"
        values["shared_folder"] = sharedFolder ? "1" : "0"
        values["snippets"] = snippetsOn ? "1" : "0"
        let pre = snippetPrefix.trimmingCharacters(in: .whitespaces)
        values["snippet_prefix"] = pre.isEmpty ? ";" : String(pre.prefix(3))
        values["snippet_trigger"] = snippetTrigger
        values["drop_dir"] = dropDir
        let order = ["id", "name", "code", "pair", "edge", "hold", "theme", "panic", "enabled", "clipboard", "lock_sync", "peer_ip", "exclude", "block_fullscreen", "drop_files", "drop_links", "shortcuts", "drop_dir", "never_sleep", "beta", "sound_in", "sound_share", "mic_share", "theme_sync", "wake", "game_mode", "snippets", "snippet_prefix", "snippet_trigger", "shared_folder", "sound_out_dev", "mic_dev", "sound_mute", "pomo_work", "pomo_break", "pomo_sound", "switch", "switch_key", "locate_mouse", "drop_here", "cam_share", "phone_app"]
        // Clés connues dans l'ordre, puis celles ajoutées par une version plus récente.
        let keys = order + values.keys.filter { !order.contains($0) }.sorted()
        let text = (keys.compactMap { k in values[k].map { "\(k)=\($0)" } } + peerLines).joined(separator: "\n") + "\n"
        try? FileManager.default.createDirectory(at: configURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? text.write(to: configURL, atomically: true, encoding: .utf8)
        configDate = (try? FileManager.default.attributesOfItem(atPath: configURL.path))?[.modificationDate] as? Date
        _ = control("reload")
        show(message)
    }

    private var polling = false
    private var configDate: Date?

    /// Réglages communs changés par un autre ordinateur : relus depuis le disque.
    func refreshShared() {
        guard let d = (try? FileManager.default.attributesOfItem(atPath: configURL.path))?[.modificationDate] as? Date else { return }
        if configDate == d { return }
        configDate = d
        guard let text = try? String(contentsOf: configURL, encoding: .utf8) else { return }
        var v: [String: String] = [:]
        for line in text.split(separator: "\n") {
            let parts = line.split(separator: "=", maxSplits: 1).map(String.init)
            if parts.count == 2 { v[parts[0]] = parts[1] }
        }
        clipboard = (v["clipboard"] ?? "1") != "0"
        lockSync = (v["lock_sync"] ?? "1") != "0"
        dropFiles = (v["drop_files"] ?? "1") != "0"
        dropLinks = (v["drop_links"] ?? "1") != "0"
        for k in ["clipboard", "lock_sync", "drop_files", "drop_links"] { values[k] = v[k] }
    }

    /// Demande l'état à l'appli en arrière-plan (la fenêtre ne se fige jamais).
    func poll() {
        refreshShared()
        if polling { return }
        polling = true
        DispatchQueue.global(qos: .userInitiated).async {
            let reply = control("status", wantReply: true)
            DispatchQueue.main.async {
                self.polling = false
                self.apply(reply)
            }
        }
    }

    private func apply(_ reply: String?) {
        guard let reply = reply else {
            running = false
            return
        }
        running = true
        var found: [(id: String, os: String, paired: Bool, name: String)] = []
        var mine: [(edge: String, code: String, online: Bool, name: String)] = []
        var old: [(name: String, version: String, newer: Bool)] = []
        var info: [String: (battery: String, wake: Bool)] = [:]
        var outs: [String] = []
        var ins: [String] = []
        defer {
            if running { outDevs = outs; inDevs = ins }
            devices = found
            outdated = old
            peerInfo = info
            edgeChoices = edgeChoices.filter { Date().timeIntervalSince($0.value.at) < 2.5 }
            peers = mine.map { p in
                if let c = edgeChoices[p.code] { return (edge: c.edge, code: p.code, online: p.online, name: p.name) }
                return p
            }
        }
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
            case "setup": setupDone = parts[1] == "1"
            case "access": accessAllowed = parts[1] == "1"
            case "lang":
                if lang != parts[1] { Translator.shared.setLang(parts[1]); lang = parts[1] }
            case "pairmsg": pairMsg = parts[1]
            case "avail": avail = parts[1]
            case "audio": audioText = parts[1]
            case "mybattery": myBattery = parts[1]
            case "outdev": outs.append(parts[1])
            case "indev": ins.append(parts[1])
            case "stats": statsText = parts[1]
            case "usage": usageText = parts[1]
            case "peerinfo":
                let d = parts[1].split(separator: "|", maxSplits: 2, omittingEmptySubsequences: false).map(String.init)
                if d.count == 3 { info[d[0]] = (battery: d[2], wake: d[1] == "1") }
            case "micdriver": micInstalled = parts[1] == "1"
            case "updating":
                if parts[1] == "1" { installingSince = installingSince ?? Date() }
                // Appli relancée (ou installation ratée) : fin de l'attente.
                else if let s = installingSince, Date().timeIntervalSince(s) > 3 { installingSince = nil }
            case "outdated":
                let d = parts[1].split(separator: "|", maxSplits: 2).map(String.init)
                if d.count == 3 { old.append((name: d[2], version: d[1], newer: d[0] == "1")) }
            case "dropdir": dropDirShown = parts[1]
            case "peer":
                let d = parts[1].split(separator: "|", maxSplits: 3).map(String.init)
                if d.count == 4 { mine.append((edge: d[0], code: d[1], online: d[2] == "1", name: d[3])) }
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
            save(T("Address saved"))
        } else {
            show(T("Invalid address (e.g. 192.168.1.20)"))
        }
    }

    var snipsURL: URL { configURL.deletingLastPathComponent().appendingPathComponent("snippets.txt") }

    func loadSnips() {
        let text = (try? String(contentsOf: snipsURL, encoding: .utf8)) ?? ""
        snips = text.split(separator: "\n").compactMap { line in
            let parts = line.split(separator: "\t", maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
            guard parts.count == 2 else { return nil }
            return Snip(key: parts[0], text: parts[1].replacingOccurrences(of: "\\n", with: "\n"))
        }
    }

    /// Enregistre sans message (saisie au fil de l'eau).
    func saveSnipsQuietly() {
        if snips.isEmpty || !FileManager.default.fileExists(atPath: snipsURL.path) {
            let defaults = ["mail", "phone", "addr", "sig", "date", "time"]
            for k in defaults where !snips.contains(where: { $0.key == k }) {
                snips.append(Snip(key: k, text: k == "date" ? "{date}" : (k == "time" ? "{time}" : "")))
            }
        }
        let text = snips
            .filter { !$0.key.trimmingCharacters(in: .whitespaces).isEmpty }
            .map { $0.key.lowercased() + "\t" + $0.text.replacingOccurrences(of: "\n", with: "\\n") + "\n" }
            .joined()
        try? text.write(to: snipsURL, atomically: true, encoding: .utf8)
    }

    func saveSnips() {
        let text = snips
            .filter { !$0.key.trimmingCharacters(in: .whitespaces).isEmpty }
            .map { $0.key.lowercased().replacingOccurrences(of: " ", with: "").replacingOccurrences(of: "\t", with: "") + "\t" + $0.text.replacingOccurrences(of: "\n", with: "\\n") + "\n" }
            .joined()
        try? text.write(to: snipsURL, atomically: true, encoding: .utf8)
        show(T("Shortcuts saved (on your other computers too)"))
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

    func forget(_ code: String) {
        _ = control("peer-forget=\(code)")
        show(T("Computer forgotten"))
    }

    /// Côtés choisis à l'instant : affichés tels quels le temps que l'appli confirme.
    private var edgeChoices: [String: (edge: String, at: Date)] = [:]

    /// Partie du bord en cours de réglage (poignée tenue), par code.
    @Published var spanDrafts: [String: (Double, Double)] = [:]

    /// Partie du bord qui mène à cet ordinateur (ligne peer=bord|code|nom|début|fin).
    func span(_ code: String) -> (Double, Double) {
        if let d = spanDrafts[code] { return d }
        let n = Model.normalize(code)
        for line in peerLines {
            let f = line.dropFirst(5).split(separator: "|", omittingEmptySubsequences: false).map(String.init)
            if f.count >= 5, Model.normalize(f[1]) == n, let a = Double(f[3]), let b = Double(f[4]) { return (a, b) }
        }
        return (0, 1)
    }

    func setSpan(_ code: String, _ s: (Double, Double)) {
        spanDrafts[code] = nil
        let n = Model.normalize(code)
        peerLines = peerLines.map { line in
            var f = line.dropFirst(5).split(separator: "|", omittingEmptySubsequences: false).map(String.init)
            guard f.count >= 3, Model.normalize(f[1]) == n else { return line }
            f = Array(f.prefix(3)) + [String(format: "%.3f", s.0), String(format: "%.3f", s.1)]
            return "peer=" + f.joined(separator: "|")
        }
        _ = control(String(format: "peer-span=%@|%.3f|%.3f", code, s.0, s.1))
        show(T("Alignment saved"))
    }

    func setEdge(_ code: String, _ edge: String) {
        edgeChoices[code] = (edge, Date())
        peers = peers.map { $0.code == code ? (edge: edge, code: $0.code, online: $0.online, name: $0.name) : $0 }
        _ = control("peer-edge=\(code)|\(edge)")
        show(T("Position saved (on the other computer too)"))
    }

    static func display(_ s: String) -> String {
        let n = normalize(s)
        guard n.count == 8 else { return n }
        return String(n.prefix(4)) + "-" + String(n.suffix(4))
    }

    func pair() {
        let c = Model.normalize(otherCode)
        if c.count != 8 {
            pairError = true; pairMessage = T("Error: the code has 8 characters (e.g. ABCD-EFGH).")
        } else if c == Model.normalize(code) {
            pairError = true
            pairMessage = T("Error: that's this device's code. Type the one shown on the other computer.")
        } else {
            _ = control("peer-add=\(c)")
            otherCode = ""
            pairError = false; pairMessage = T("Code saved: connecting…")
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

    var switchName: String { Model.shortcutName(switchMods, switchKey) }

    func startRecordingSwitch() {
        recordingSwitch = true
        startRecording()
    }

    func stopRecording() {
        recording = false
        recordingSwitch = false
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
            panicError = T("Error: this key isn't supported."); return
        }
        guard mods != 0 else {
            panicError = T("Error: add at least Ctrl, Option or Shift to the combination."); return
        }
        if recordingSwitch {
            switchMods = mods
            switchKey = hid
            switchOn = true
            stopRecording()
            save(T("Shortcut saved"))
            return
        }
        panicMods = mods
        panicKey = hid
        stopRecording()
        save(T("Panic key saved"))
    }

    func resetPanic() {
        panicMods = 3; panicKey = 0x29
        save(T("Panic key reset"))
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
        case 0x28: return T("Return")
        case 0x29: return T("Esc")
        case 0x2A: return T("Backspace")
        case 0x2B: return T("Tab")
        case 0x2C: return T("Space")
        case 0x3A...0x45: return "F\(hid - 0x3A + 1)"
        case 0x4A: return T("Home")
        case 0x4B: return T("Page Up")
        case 0x4C: return T("Del")
        case 0x4D: return T("End")
        case 0x4E: return T("Page Down")
        case 0x4F: return "→"
        case 0x50: return "←"
        case 0x51: return "↓"
        case 0x52: return "↑"
        default: return "\(T("Key")) \(String(hid))"
        }
    }

    static func shortcutName(_ mods: Int, _ hid: Int) -> String {
        var parts: [String] = []
        if mods & 1 != 0 { parts.append(T("Ctrl")) }
        if mods & 2 != 0 { parts.append(T("Option")) }
        if mods & 4 != 0 { parts.append(T("Shift")) }
        if mods & 8 != 0 { parts.append(T("Cmd")) }
        parts.append(keyName(hid))
        return parts.joined(separator: " + ")
    }

    func regenerate() {
        let alphabet = Array("ABCDEFGHJKMNPQRSTUVWXYZ23456789")
        var raw = ""
        for _ in 0..<8 { raw.append(alphabet[Int.random(in: 0..<alphabet.count)]) }
        code = Model.display(raw)
        save(T("New code generated"))
    }

    func setAutostart(_ on: Bool) {
        _ = control(on ? "autostart=1" : "autostart=0")
        autostart = on
    }
}

/// Même liste que src/shortcuts.rs (Windows → Mac).
let shortcutList: [(String, String)] = [
    ("Alt + Tab", "Cmd + Tab"),
    ("Alt + F4", "Cmd + Q"),
    ("Win + Shift + S", "Cmd + Shift + 4"),
    ("Print Screen", "Cmd + Shift + 3"),
    ("Ctrl + Shift + Esc", "Cmd + Option + Esc"),
    ("Win", "Cmd + Space"),
    ("Win + E", "Cmd + Option + Space"),
    ("Win + D", "Cmd + F3"),
    ("Ctrl + Y", "Cmd + Shift + Z"),
    ("Ctrl + ← →", "Option + ← →"),
    ("Home / End", "Cmd + ← →"),
    ("Ctrl + Tab", "Ctrl + Tab"),
    ("Win + Tab", "Ctrl + ↑"),
    ("Ctrl + Win + ← →", "Ctrl + ← →"),
    ("Win + L", "Ctrl + Cmd + Q"),
    ("Win + ↓", "Cmd + M"),
    ("Win + R", "Cmd + Space"),
    ("F5", "Cmd + R"),
    ("Ctrl + wheel", "Cmd + = / -"),
]

// MARK: - Traductions (mêmes fichiers que l'appli : i18n/langs.tsv + i18n/<code>.tsv, copiés dans le .app)

final class Translator {
    static let shared = Translator()
    private(set) var langs: [(String, String)] = []
    private var tables: [String: [String: String]] = [:]
    private var current: [String: String] = [:]
    private var isEnglish = true

    init(i18nDir: URL? = Bundle.main.url(forResource: "i18n", withExtension: nil), configURL: URL = traverseConfigURL) {
        if let dir = i18nDir,
           let raw = try? String(contentsOf: dir.appendingPathComponent("langs.tsv"), encoding: .utf8) {
            let text = raw.replacingOccurrences(of: "\r\n", with: "\n")
            for line in text.split(separator: "\n", omittingEmptySubsequences: true) {
                let cols = line.split(separator: "\t", omittingEmptySubsequences: false)
                guard let first = cols.first else { continue }
                let code = String(first).trimmingCharacters(in: .whitespaces)
                guard !code.isEmpty else { continue }
                let rawName = cols.count > 1 ? String(cols[1]).trimmingCharacters(in: .whitespaces) : ""
                let name = rawName.isEmpty ? code : rawName
                langs.append((code, name))
            }
            for (code, _) in langs where code != "en" {
                guard let t = try? String(contentsOf: dir.appendingPathComponent("\(code).tsv"), encoding: .utf8) else { continue }
                var dict: [String: String] = [:]
                for line in t.replacingOccurrences(of: "\r\n", with: "\n").split(separator: "\n", omittingEmptySubsequences: false).dropFirst() {
                    let parts = line.split(separator: "\t", maxSplits: 1, omittingEmptySubsequences: false)
                    if parts.count == 2 {
                        let key = String(parts[0]).replacingOccurrences(of: "\\n", with: "\n")
                        dict[key] = String(parts[1]).replacingOccurrences(of: "\\n", with: "\n")
                    }
                }
                tables[code] = dict
            }
        }
        let cfg = (try? String(contentsOf: configURL, encoding: .utf8)) ?? ""
        setLang(Translator.savedLang(from: cfg))
    }

    static func savedLang(from text: String) -> String {
        for line in text.replacingOccurrences(of: "\r\n", with: "\n").split(separator: "\n") {
            let parts = line.split(separator: "=", maxSplits: 1)
            if parts.count == 2 && parts[0] == "lang" {
                let v = String(parts[1]).trimmingCharacters(in: .whitespacesAndNewlines)
                if !v.isEmpty { return v }
            }
        }
        return "auto"
    }

    static func code(for locale: String) -> String {
        let l = locale.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "_", with: "-").lowercased()
        if l == "zh" || l.hasPrefix("zh-") {
            if l.contains("hans") { return "zh-Hans" }
            if l.contains("hant") || l.contains("-tw") || l.contains("-hk") || l.contains("-mo") { return "zh-Hant" }
            return "zh-Hans"
        }
        let code = String(l.prefix(2))
        return code.count == 2 && code.allSatisfy { $0.isASCII && $0.isLetter } ? code : "en"
    }

    func allTranslations(for key: String) -> [String] {
        var out = [key]
        for (code, _) in langs where code != "en" {
            if let val = tables[code]?[key], !val.isEmpty, !out.contains(val) {
                out.append(val)
            }
        }
        return out
    }

    func setLang(_ code: String) {
        var c = code
        if c == "auto" || c.isEmpty { c = Translator.code(for: Locale.preferredLanguages.first ?? "en") }
        if !langs.contains(where: { $0.0 == c }) {
            c = langs.contains(where: { $0.0 == "en" }) ? "en" : (langs.first?.0 ?? "en")
        }
        isEnglish = c == "en"
        current = tables[c] ?? [:]
    }

    func tr(_ key: String) -> String {
        if isEnglish { return key }
        guard let s = current[key], !s.isEmpty else { return key }
        return s
    }
}

/// Texte traduit (clé = texte anglais).
func T(_ key: String) -> String { Translator.shared.tr(key) }

/// Texte traduit avec des trous {} remplis dans l'ordre.
func T(_ key: String, _ args: String...) -> String {
    var out = T(key)
    for a in args {
        if let r = out.range(of: "{}") { out.replaceSubrange(r, with: a) }
    }
    return out
}

// MARK: - Premier lancement

struct WizardView: View {
    @EnvironmentObject var m: Model

    var body: some View {
        VStack(spacing: 0) {
            // En-tête : logo, étape, pastilles.
            Image(nsImage: NSApp.applicationIconImage)
                .resizable()
                .frame(width: 64, height: 64)
                .padding(.top, 28)
            Text(T("Step {} of {}", String(m.wizardStep + 1), "6"))
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(.top, 10)
            HStack(spacing: 6) {
                ForEach(0..<6) { i in
                    Capsule().fill(i <= m.wizardStep ? Color.accentColor : Color.secondary.opacity(0.25)).frame(width: 22, height: 5)
                }
            }
            .padding(.top, 6)

            ScrollView {
                VStack(spacing: 14) {
                    switch m.wizardStep {
                    case 0: language
                    case 1: permissions
                    case 2: find
                    case 3: place
                    case 4: options
                    default: lastTouches
                    }
                }
                .padding(.horizontal, 32)
                .padding(.top, 18)
                .padding(.bottom, 12)
            }

            // Bas : grand bouton, puis Retour / Plus tard.
            VStack(spacing: 10) {
                Button {
                    if m.wizardStep < 5 { m.wizardStep += 1 } else { _ = control("setup-done") }
                } label: {
                    Text(m.wizardStep == 5 ? T("Finish") : (m.wizardStep == 2 && m.peers.isEmpty ? T("Skip") : T("Next")))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 4)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .keyboardShortcut(.defaultAction)
                HStack {
                    if m.wizardStep > 0 {
                        Button(T("Back")) { m.wizardStep -= 1 }.buttonStyle(.link)
                    }
                    Spacer()
                    if m.wizardStep < 5 {
                        Button(T("Later")) { _ = control("setup-done") }.buttonStyle(.link).foregroundStyle(.secondary)
                    }
                }
            }
            .padding(.horizontal, 32)
            .padding(.bottom, 24)
        }
        .frame(width: 460, height: 640)
    }

    func header(_ t: String, _ sub: String) -> some View {
        VStack(spacing: 8) {
            Text(t).font(.system(size: 22, weight: .semibold)).multilineTextAlignment(.center)
            Text(sub).foregroundStyle(.secondary).multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity)
        .padding(.bottom, 6)
    }

    /// Ligne cliquable pleine largeur, cochée si choisie.
    func choice(_ title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack {
                Text(title)
                Spacer()
                if selected { Image(systemName: "checkmark.circle.fill").foregroundStyle(Color.accentColor) }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .contentShape(Rectangle())
            .background(RoundedRectangle(cornerRadius: 9).fill(selected ? Color.accentColor.opacity(0.12) : Color.secondary.opacity(0.08)))
        }
        .buttonStyle(.plain)
    }

    var language: some View {
        VStack(spacing: 8) {
            header(T("Welcome to Traverse"), T("One mouse and keyboard for all your computers. A few settings and you're ready."))
            let cur = m.lang.isEmpty ? "auto" : m.lang
            choice(T("Automatic (system language)"), selected: cur == "auto") { pick("auto") }
            ForEach(Translator.shared.langs, id: \.0) { l in
                choice(l.1, selected: cur == l.0) { pick(l.0) }
            }
        }
    }

    func pick(_ l: String) {
        Translator.shared.setLang(l)
        m.lang = l
        _ = control("lang=\(l)")
    }

    func permission(_ ok: Bool, _ name: String, _ why: String, _ pane: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Image(systemName: ok ? "checkmark.circle.fill" : "exclamationmark.circle.fill")
                    .foregroundStyle(ok ? Color.green : Color.orange).font(.title3)
                Text(name).font(.headline)
                Spacer()
            }
            Text(why).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            if !ok {
                Button(T("Open Settings")) {
                    if pane == "ScreenCapture" { _ = control("screen-permission") }
                    NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_\(pane)")!)
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.08)))
    }

    var permissions: some View {
        VStack(spacing: 10) {
            header(T("Permissions"), T("macOS needs your OK. Turn Traverse on in both lists (if Traverse is already there, remove it with − and add it back with +)."))
            permission(m.accessAllowed, T("Accessibility (required)"), T("To move the mouse and type on this Mac."), "Accessibility")
            permission(m.screenAllowed, T("Screen Recording (recommended)"), T("Only for the distortion animation when switching. Without it, a simple glow is shown."), "ScreenCapture")
        }
    }

    var find: some View {
        VStack(spacing: 10) {
            header(T("Find your other computer"), T("Install Traverse on the other computer (same Wi-Fi or router), then click Connect and accept over there."))
            if m.devices.isEmpty {
                VStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(T("No other computer with Traverse yet.")).foregroundStyle(.secondary).multilineTextAlignment(.center)
                }
                .padding(.vertical, 18)
            }
            ForEach(m.devices, id: \.id) { d in
                HStack {
                    Image(systemName: d.os == "Mac" ? "laptopcomputer" : "pc").font(.title3)
                    VStack(alignment: .leading) { Text(d.name); Text(d.os).foregroundStyle(.secondary).font(.caption) }
                    Spacer()
                    if d.paired {
                        Label(T("Connected"), systemImage: "checkmark.circle.fill").foregroundStyle(.green)
                    } else {
                        Button(T("Connect")) { _ = control("pair-request=\(d.id)") }.buttonStyle(.borderedProminent)
                    }
                }
                .padding(12)
                .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.08)))
            }
            if !m.pairMsg.isEmpty { Text(m.pairMsg).foregroundStyle(Color.accentColor).multilineTextAlignment(.center) }
            Text(T("This computer's code, if needed: {}", Model.display(m.code)))
                .foregroundStyle(.secondary).font(.callout).padding(.top, 4)
        }
    }

    func optionRow(_ title: String, _ sub: String, _ on: Binding<Bool>) -> some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).fixedSize(horizontal: false, vertical: true)
                if !sub.isEmpty {
                    Text(sub).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
            }
            Spacer(minLength: 0)
            Toggle("", isOn: on)
                .labelsHidden()
                .toggleStyle(.switch)
                .accessibilityLabel(title)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    func option(_ title: String, _ sub: String, _ on: Binding<Bool>) -> some View {
        optionRow(title, sub, on)
            .padding(12)
            .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.08)))
    }

    /// Dernière étape : son, micro, adresse pour ;mail, dossier partagé, versions expérimentales.
    /// Tout est déjà réglé : on peut juste cliquer sur Terminer.
    var lastTouches: some View {
        VStack(spacing: 8) {
            header(T("Final touches"), T("Already set up for you: change anything, or click Finish."))
            groupTitle(T("In your headset, you hear"), T("Other computers' sound plays on this one."))
            Picker("", selection: Binding(get: { m.soundIn }, set: { m.soundIn = $0; m.save(T("Setting saved")) })) {
                Text(T("The computer I control")).tag("follow")
                Text(T("All at the same time")).tag("always")
                Text(T("Only this computer's sound")).tag("never")
            }
            .pickerStyle(.radioGroup)
            .labelsHidden()
            .frame(maxWidth: .infinity, alignment: .leading)
            option(T("My microphone works on the controlled computer"), "",
                   Binding(get: { m.micShare }, set: { m.micShare = $0; m.save(T("Setting saved")) }))
            groupTitle(T("The ;mail shortcut"), T("Type ;mail then space: your address types itself. Optional."))
            TextField(T("your.address@example.com"), text: Binding(
                get: { m.snips.first(where: { $0.key == "mail" })?.text ?? "" },
                set: { v in
                    if let i = m.snips.firstIndex(where: { $0.key == "mail" }) { m.snips[i].text = v } else { m.snips.insert(Snip(key: "mail", text: v), at: 0) }
                    m.saveSnipsQuietly()
                }))
                .textFieldStyle(.roundedBorder)
            option(T("Shared folder"), T("\"Traverse Shared\" the same on all your computers."),
                   Binding(get: { m.sharedFolder }, set: { m.sharedFolder = $0; m.save(T("Setting saved")) }))
            option(T("Experimental versions"), T("Get new features before everyone else. They may have bugs."),
                   Binding(get: { m.beta }, set: { m.beta = $0; m.save(T("Setting saved")) }))
        }
    }

    var options: some View {
        VStack(spacing: 8) {
            header(T("Your options"), T("Choose what Traverse shares. You can change everything later in settings."))
            groupTitle(T("On all your computers"), T("Changed here, changed on every connected computer."))
            option(T("Shared clipboard"), T("Text, images and files copied on one computer can be pasted on the other."),
                   Binding(get: { m.clipboard }, set: { m.clipboard = $0; m.save(T("Setting saved")) }))
            option(T("Synced lock and sleep"), T("Locking or sleeping one computer does the same on the other."),
                   Binding(get: { m.lockSync }, set: { m.lockSync = $0; m.save(T("Setting saved")) }))
            option(T("Drag files"), T("A file dragged against the edge lands in Downloads on the other computer."),
                   Binding(get: { m.dropFiles }, set: { m.dropFiles = $0; m.save(T("Setting saved")) }))
            option(T("Drag links"), T("A link, or the padlock in the address bar, dragged against the edge opens the page on the other computer."),
                   Binding(get: { m.dropLinks }, set: { m.dropLinks = $0; m.save(T("Setting saved")) }))
            groupTitle(T("On this computer only"), T("Each computer keeps its own choice."))
            option(T("Open at login"), T("Traverse starts with the Mac."), Binding(get: { m.autostart }, set: { m.setAutostart($0) }))
            option(T("Never sleep"), T("This computer no longer goes to sleep and the screen no longer turns off on its own."),
                   Binding(get: { m.neverSleep }, set: { m.neverSleep = $0; m.save(T("Setting saved")) }))
            if m.dropFiles {
                VStack(alignment: .leading, spacing: 8) {
                    optionRow(
                        T("Drop where I release"),
                        T("Into the Explorer or Finder window, or onto the desktop, under the mouse. Otherwise: the folder below."),
                        Binding(get: { m.dropHere }, set: { m.dropHere = $0; m.save(T("Setting saved")) })
                    )
                    Divider()
                    Text(T("Folder for received files"))
                    Text(m.dropDirShown).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                    HStack(spacing: 8) {
                        Button(T("Choose…")) {
                            let panel = NSOpenPanel()
                            panel.canChooseDirectories = true
                            panel.canChooseFiles = false
                            panel.canCreateDirectories = true
                            panel.message = T("Where should received files go?")
                            if panel.runModal() == .OK, let url = panel.url {
                                m.dropDir = url.path
                                m.save(T("Folder saved"))
                            }
                        }
                        Button(T("Desktop")) {
                            m.dropDir = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Desktop").path
                            m.save(T("Folder saved"))
                        }
                        Button(T("Downloads")) { m.dropDir = ""; m.save(T("Folder saved")) }
                    }
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.08)))
            }
        }
    }

    func groupTitle(_ t: String, _ sub: String) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(t).font(.subheadline.weight(.semibold))
            Text(sub).font(.caption).foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.top, 6)
    }

    var place: some View {
        VStack(spacing: 12) {
            header(T("Where is it?"), T("Click the side of your screen where each computer is. The mouse will cross through that edge."))
            if m.peers.isEmpty {
                Text(T("You can add some later in Settings › Devices.")).foregroundStyle(.secondary).multilineTextAlignment(.center)
            }
            ForEach(m.peers, id: \.code) { p in
                VStack(spacing: 8) {
                    Text(p.name).font(.headline).lineLimit(1).truncationMode(.tail)
                    EdgePicker(current: p.edge, label: p.name, here: m.name) { m.setEdge(p.code, $0) }
                }
                .padding(12)
                .frame(maxWidth: .infinity)
                .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.08)))
            }
        }
    }
}

/// Schéma cliquable : cet écran au centre, l'autre ordinateur sur un des 4 côtés.
struct EdgePicker: View {
    let current: String
    let label: String
    var here: String = ""
    let pick: (String) -> Void

    func spot(_ edge: String, _ w: CGFloat, _ h: CGFloat) -> some View {
        let on = edge == current
        return Button { pick(edge) } label: {
            Text(on ? label : "").font(.caption).lineLimit(1)
                .frame(width: w, height: h)
                .background(RoundedRectangle(cornerRadius: 8).fill(on ? Color.accentColor.opacity(0.18) : Color.clear))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(on ? Color.accentColor : Color.secondary.opacity(0.35), lineWidth: on ? 1.5 : 1))
        }
        .buttonStyle(.plain)
    }

    var body: some View {
        VStack(spacing: 8) {
            spot("top", 110, 30)
            HStack(spacing: 8) {
                spot("left", 78, 56)
                VStack(spacing: 2) {
                    Text(here.isEmpty ? T("This screen") : here).font(.callout.weight(.semibold)).lineLimit(1).truncationMode(.tail)
                    Text(T("Main computer")).font(.caption2).foregroundStyle(.secondary)
                }
                .padding(.horizontal, 6)
                .frame(width: 110, height: 68)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.18)))
                spot("right", 78, 56)
            }
            spot("bottom", 110, 30)
        }
        .frame(maxWidth: .infinity)
    }
}

// MARK: - Pages

enum Page: String, CaseIterable, Identifiable {
    case news = "What's new"
    case general = "General"
    case devices = "Devices"
    case passage = "Switching"
    case snippets = "Text shortcuts"
    case sound = "Sound"
    case update = "Updates"
    case about = "About"

    var id: Self { self }

    var symbol: String {
        switch self {
        case .news: return "sparkles"
        case .general: return "gearshape.fill"
        case .devices: return "laptopcomputer.and.iphone"
        case .passage: return "arrow.right.to.line"
        case .snippets: return "character.cursor.ibeam"
        case .sound: return "speaker.wave.2.fill"
        case .update: return "arrow.down.circle.fill"
        case .about: return "info.circle.fill"
        }
    }

    var tint: Color {
        switch self {
        case .news: return .orange
        case .general: return .gray
        case .devices: return .blue
        case .passage: return .green
        case .snippets: return .teal
        case .sound: return .pink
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
        if m.installing {
            VStack(spacing: 18) {
                ProgressView().controlSize(.large)
                Text(T("Installing, please wait…")).font(.title3.weight(.semibold))
                Text(T("Traverse will restart by itself in a few seconds.")).foregroundStyle(.secondary)
            }
            .frame(minWidth: 700, idealWidth: 780, maxWidth: .infinity, minHeight: 460, idealHeight: 560, maxHeight: .infinity)
            .preferredColorScheme(m.theme == "dark" ? .dark : (m.theme == "light" ? .light : nil))
        } else if !m.setupDone && m.running {
            WizardView()
                .preferredColorScheme(m.theme == "dark" ? .dark : (m.theme == "light" ? .light : nil))
        } else {
            mainView.frame(minWidth: 700, idealWidth: 780, minHeight: 460, idealHeight: 560)
        }
    }

    var mainView: some View {
        NavigationSplitView {
            List(Page.allCases.filter { $0 != .news || !m.news.isEmpty }, selection: $m.page) { p in
                Label { Text(T(p.rawValue)) } icon: { Tile(page: p) }
                    .tag(p)
            }
            .navigationSplitViewColumnWidth(min: 190, ideal: 210, max: 240)
        } detail: {
            detail(m.page ?? .general)
                .navigationTitle(T((m.page ?? .general).rawValue))
        }
        .preferredColorScheme(m.theme == "dark" ? .dark : (m.theme == "light" ? .light : nil))
    }

    func saveProfile() {
        let name = m.newProfile.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        m.newProfile = ""
        m.profileCommand("profile-save=\(name)")
    }

    func detail(_ p: Page) -> some View {
        ScrollViewReader { proxy in
        Form {
            ForEach(Array(m.outdated.enumerated()), id: \.offset) { _, o in
                Section {
                    Label {
                        Text(o.newer
                             ? T("{} has an older version of Traverse ({}): update it to {} so they work together.", o.name, o.version, Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")
                             : T("{} has a newer version of Traverse ({}): update this computer so they work together.", o.name, o.version))
                    } icon: {
                        Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                    }
                }
            }
            if !m.running {
                Section {
                    LabeledContent(T("Traverse isn't running")) {
                        Button(T("Start")) {
                            NSWorkspace.shared.open(URL(fileURLWithPath: "/Applications/Traverse.app"))
                        }
                    }
                }
            }
            switch p {
            case .news: newsPage
            case .general: general
            case .devices: devices
            case .passage: passage
            case .snippets: snippets
            case .sound: sound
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
        // « Régler » dans les nouveautés : on descend jusqu'au réglage.
        .onChange(of: m.focus) { key in
            if let key { withAnimation(.easeInOut(duration: 0.35)) { proxy.scrollTo(key, anchor: .center) } }
        }
        }
    }

    var general: some View {
        Group {
            Section {
                Toggle(isOn: Binding(get: { m.enabled }, set: { on in
                    m.enabled = on
                    _ = control(on ? "enabled=1" : "enabled=0")
                    m.show(on ? T("Traverse on") : T("Traverse paused"))
                })) {
                    Text(T("Traverse on")).font(.headline)
                    Text(m.enabled
                         ? T("Mouse, keyboard, clipboard… Switching it here switches it on the other computer too.")
                         : T("Paused: still connected, but nothing goes from one computer to the other."))
                }
            }
            Section {
                Picker(T("Appearance"), selection: Binding(get: { m.theme }, set: { m.theme = $0; m.save(T("Appearance saved")) })) {
                    Text(T("System")).tag("system")
                    Text(T("Light")).tag("light")
                    Text(T("Dark")).tag("dark")
                }
                .pickerStyle(.segmented)
                Picker(T("Language"), selection: Binding(get: { m.lang.isEmpty ? "auto" : m.lang }, set: { l in
                    Translator.shared.setLang(l)
                    m.lang = l
                    _ = control("lang=\(l)")
                })) {
                    Text(T("Automatic (system language)")).tag("auto")
                    ForEach(Translator.shared.langs, id: \.0) { l in Text(l.1).tag(l.0) }
                }
                LabeledContent {
                    Button(T("Restart")) { m.wizardStep = 0; _ = control("setup-again") }
                } label: {
                    Text(T("Initial setup"))
                    Text(T("Go through the first-launch steps again."))
                }
                Toggle(isOn: Binding(get: { m.autostart }, set: { m.setAutostart($0) })) {
                    Text(T("Open at login"))
                    Text(T("Traverse starts with the Mac."))
                }
            }
            Section {
                LabeledContent {
                    HStack(spacing: 8) {
                        TextField("", text: $m.name, prompt: Text(T("Name")))
                            .frame(width: 220)
                            .onSubmit { m.save(T("Name saved")) }
                        Button(T("Save")) { m.save(T("Name saved")) }
                    }
                } label: {
                    Text(T("This device's name"))
                    Text(T("Shown on the other computer. Click the field to change it."))
                }
            }
            Section {
                Toggle(isOn: Binding(get: { m.clipboard }, set: { m.clipboard = $0; m.save($0 ? T("Shared clipboard on") : T("Shared clipboard off")) })) {
                    Text(T("Shared clipboard"))
                    Text(T("Text, images and files copied on one computer can be pasted on the other."))
                }
                Toggle(isOn: Binding(get: { m.lockSync }, set: { m.lockSync = $0; m.save($0 ? T("Sync on") : T("Sync off")) })) {
                    Text(T("Synced lock and sleep"))
                    Text(T("Locking or sleeping one computer does the same on the other."))
                }
                .anchor("lock_sync", m)
                Toggle(isOn: Binding(get: { m.dropFiles }, set: { m.dropFiles = $0; m.save(T("Setting saved")) })) {
                    Text(T("Drag files"))
                    Text(T("A file dragged against the edge lands in Downloads on the other computer."))
                }
                Toggle(isOn: Binding(get: { m.dropLinks }, set: { m.dropLinks = $0; m.save(T("Setting saved")) })) {
                    Text(T("Drag links"))
                    Text(T("A link, or the padlock in the address bar, dragged against the edge opens the page on the other computer."))
                }
            } header: {
                Text(T("On all your computers"))
            } footer: {
                Text(T("Changed here, changed on every connected computer.")).foregroundStyle(.secondary)
            }
            Section {
                Toggle(isOn: Binding(get: { m.neverSleep }, set: { m.neverSleep = $0; m.save(T("Setting saved")) })) {
                    Text(T("Never sleep"))
                    Text(T("This computer no longer goes to sleep and the screen no longer turns off on its own."))
                }
                Stepper(value: Binding(get: { m.pomoWork }, set: { m.pomoWork = $0; m.save(T("Setting saved")) }), in: 5...180, step: 5) {
                    Text(T("Pomodoro") + " · " + T("Focus (minutes)") + " : \(m.pomoWork)").anchor("pomo", m)
                    Text(T("Start it from the icon menu. The time left is shown live."))
                }
                Stepper(value: Binding(get: { m.pomoBreak }, set: { m.pomoBreak = $0; m.save(T("Setting saved")) }), in: 1...60) {
                    Text(T("Break (minutes)") + " : \(m.pomoBreak)")
                }
                LabeledContent {
                    HStack {
                        Picker("", selection: Binding(get: { m.pomoSound.isEmpty ? systemSounds().first?.path ?? "" : m.pomoSound }, set: {
                            m.pomoSound = $0; m.save(T("Setting saved")); NSSound(contentsOfFile: $0, byReference: true)?.play()
                        })) {
                            ForEach(systemSounds(), id: \.path) { Text($0.name).tag($0.path) }
                            if !m.pomoSound.isEmpty && !systemSounds().contains(where: { $0.path == m.pomoSound }) {
                                Text(URL(fileURLWithPath: m.pomoSound).lastPathComponent).tag(m.pomoSound)
                            }
                        }
                        .labelsHidden()
                        .frame(width: 150)
                        Button(T("Listen")) {
                            NSSound(contentsOfFile: m.pomoSound.isEmpty ? (systemSounds().first?.path ?? "") : m.pomoSound, byReference: true)?.play()
                        }
                        Button(T("File…")) {
                            let panel = NSOpenPanel()
                            panel.allowedContentTypes = [.audio]
                            panel.title = T("Pomodoro end sound")
                            if panel.runModal() == .OK, let url = panel.url {
                                m.pomoSound = url.path
                                m.save(T("Setting saved"))
                            }
                        }
                    }
                } label: {
                    Text(T("End sound"))
                }
                Toggle(isOn: Binding(get: { m.themeSync }, set: { m.themeSync = $0; m.save(T("Setting saved")) })) {
                    Text(T("Synced light/dark theme"))
                    Text(T("Switch one computer to dark mode: the others follow."))
                }
                Toggle(isOn: Binding(get: { m.gameMode }, set: { m.gameMode = $0; m.save(T("Setting saved")) })) {
                    Text(T("Automatic game mode"))
                    Text(T("Fullscreen game or video: shared clipboard and pop-ups paused."))
                }
                .anchor("game_mode", m)
                Toggle(isOn: Binding(get: { m.camShare }, set: { on in
                    m.camShare = on
                    m.save(T("Setting saved"))
                })) {
                    Text(T("Share my camera"))
                    Text(T("On your PC: icon menu › Other computers › Use its camera. On only while the PC uses it (green light)."))
                }
                .anchor("cam_share", m)
                LabeledContent {
                    HStack(spacing: 12) {
                        Button(T("QR code")) { _ = control("phone-app-qr") }
                        Toggle("", isOn: Binding(get: { m.phoneApp }, set: { m.phoneApp = $0; m.save(T("Setting saved")) }))
                            .labelsHidden().toggleStyle(.switch)
                    }
                } label: {
                    Text(T("Phone app"))
                    Text(T("A page on the phone's home screen: send photos, files and text to this computer."))
                }
                .anchor("phone_app", m)
                LabeledContent {
                    HStack(spacing: 12) {
                        Button(T("Open")) {
                            let home = FileManager.default.homeDirectoryForCurrentUser
                            let names = Translator.shared.allTranslations(for: "Traverse Shared")
                            let dir = names.map { home.appendingPathComponent($0) }.first { FileManager.default.fileExists(atPath: $0.path) }
                            NSWorkspace.shared.open(dir ?? home)
                        }
                        Toggle("", isOn: Binding(get: { m.sharedFolder }, set: { m.sharedFolder = $0; m.save(T("Setting saved")) }))
                            .labelsHidden().toggleStyle(.switch)
                    }
                } label: {
                    Text(T("Shared folder"))
                    Text(T("What you put in \"Traverse Shared\" (your home folder) is copied to your other computers."))
                }
                .anchor("shared_folder", m)
                if m.dropFiles {
                    Toggle(isOn: Binding(get: { m.dropHere }, set: { m.dropHere = $0; m.save(T("Setting saved")) })) {
                        Text(T("Drop where I release"))
                        Text(T("Into the Explorer or Finder window, or onto the desktop, under the mouse. Otherwise: the folder below."))
                    }
                    .anchor("drop_here", m)
                    VStack(alignment: .leading, spacing: 8) {
                        Text(T("Folder for received files"))
                        Text(m.dropDirShown).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                        HStack(spacing: 8) {
                            Button(T("Downloads")) { m.dropDir = ""; m.save(T("Folder saved")) }
                            Button(T("Desktop")) {
                                m.dropDir = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Desktop").path
                                m.save(T("Folder saved"))
                            }
                            Button(T("Choose…")) {
                                let panel = NSOpenPanel()
                                panel.canChooseDirectories = true
                                panel.canChooseFiles = false
                                panel.canCreateDirectories = true
                                panel.message = T("Where should received files go?")
                                if panel.runModal() == .OK, let url = panel.url {
                                    m.dropDir = url.path
                                    m.save(T("Folder saved"))
                                }
                            }
                        }
                    }
                }
            } header: {
                Text(T("On this computer only"))
            } footer: {
                Text(T("Each computer keeps its own choice.")).foregroundStyle(.secondary)
            }
        }
    }

    var devices: some View {
        Group {
            Section {
                if m.peers.isEmpty {
                    Text(T("None yet. Connect a computer from the list below (up to 4, one per side of the screen)."))
                        .foregroundStyle(.secondary)
                }
                ForEach(m.peers, id: \.code) { p in
                    LabeledContent {
                        HStack(spacing: 10) {
                            Picker("", selection: Binding(get: { p.edge }, set: { m.setEdge(p.code, $0) })) {
                                Text(T("Left")).tag("left")
                                Text(T("Right")).tag("right")
                                Text(T("Top")).tag("top")
                                Text(T("Bottom")).tag("bottom")
                            }
                            .pickerStyle(.segmented)
                            .labelsHidden()
                            .frame(width: 230)
                            if m.peerInfo[p.code]?.wake == true {
                                Button(T("Wake up")) { _ = control("wake=\(p.code)"); m.show(T("Wake-up signal sent")) }
                            }
                            Button(T("Forget")) { m.forget(p.code) }
                        }
                    } label: {
                        Label {
                            Text(p.name)
                            Text(!p.online ? T("Offline") : ((m.peerInfo[p.code]?.battery ?? "").isEmpty ? T("Connected. Choose which side of the screen it's on.") : T("Connected") + " · " + (m.peerInfo[p.code]?.battery ?? "")))
                        } icon: {
                            Image(systemName: "circle.fill").foregroundStyle(p.online ? Color.green : Color.secondary).font(.system(size: 8))
                        }
                    }
                }
            } header: {
                Text(T("My computers"))
            }
            Section {
                let others = m.devices.filter { !$0.paired }
                if others.isEmpty {
                    LabeledContent {
                        ProgressView().controlSize(.small)
                    } label: {
                        Text(T("Searching…"))
                        Text(T("Start Traverse on the other computer (same Wi-Fi or router)."))
                    }
                }
                ForEach(others, id: \.id) { d in
                    LabeledContent {
                        Button(T("Connect")) { _ = control("pair-request=\(d.id)") }
                            .buttonStyle(.borderedProminent)
                    } label: {
                        Label {
                            Text(d.name)
                            Text(T("{}. Click Connect, then accept on that computer.", d.os))
                        } icon: {
                            Image(systemName: d.os == "Mac" ? "laptopcomputer" : "pc")
                        }
                    }
                }
            } header: {
                Text(T("On this network"))
            } footer: {
                if !m.pairMsg.isEmpty { Text(m.pairMsg) }
            }
            Section {
                LabeledContent(T("Status")) {
                    HStack(spacing: 6) {
                        Circle().fill(m.connected ? Color.green : Color.secondary).frame(width: 8, height: 8)
                        Text(m.statusText).foregroundStyle(.secondary)
                    }
                }
            }
            Section {
                LabeledContent {
                    HStack(spacing: 10) {
                        Text(Model.display(m.code))
                            .font(.system(.title3, design: .monospaced).weight(.medium))
                            .textSelection(.enabled)
                        Button(T("Copy")) {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(Model.display(m.code), forType: .string)
                            m.show(T("Code copied"))
                        }
                    }
                } label: {
                    Text(T("This device's code"))
                    Text(T("To type on the other computer."))
                }
                LabeledContent {
                    Button(T("Generate")) { m.regenerate() }
                } label: {
                    Text(T("New code"))
                    Text(T("Devices already paired will need to type the code again."))
                }
            }
            Section {
                LabeledContent {
                    HStack {
                        TextField("", text: Binding(get: { m.otherCode }, set: { m.otherCode = Model.formatInput($0); m.pairMessage = "" }), prompt: Text("ABCD-EFGH"))
                            .font(.system(.body, design: .monospaced))
                            .frame(width: 130)
                            .onSubmit { m.pair() }
                        Button(T("Add")) { m.pair() }
                            .buttonStyle(.borderedProminent)
                    }
                } label: {
                    Text(T("Another computer's code"))
                    if m.pairMessage.isEmpty {
                        Text(T("Other way: type the code shown in its settings, Devices tab."))
                    } else {
                        Text(m.pairMessage).foregroundStyle(m.pairError ? Color.red : Color.secondary)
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
                        Button(T("Save")) { m.savePeerIP() }
                    }
                } label: {
                    Text(T("Other device's IP address"))
                    Text(m.localIP.isEmpty ? T("Optional, if the computers don't find each other.") : T("Optional, if the computers don't find each other. This computer: {}", m.localIP))
                }
            }
        }
    }

    var newsPage: some View {
        Group {
            Section {
                Text(T("Traverse {}: here's what changed.", Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""))
                    .foregroundStyle(.secondary)
            }
            Section {
                ForEach(Array(m.news.enumerated()), id: \.offset) { _, n in
                    LabeledContent {
                        let parts = n.page.split(separator: "#", maxSplits: 1).map(String.init)
                        if let target = Page.allCases.first(where: { pageKey($0) == (parts.first ?? "") }) {
                            Button(T("Set up")) { m.goTo(target, parts.count > 1 ? parts[1] : nil) }
                        }
                    } label: {
                        Text(n.title)
                        Text(n.text)
                    }
                }
            }
            Section {
                Button(T("Got it")) { m.dismissNews() }.buttonStyle(.borderedProminent)
            }
        }
    }

    func pageKey(_ p: Page) -> String {
        switch p {
        case .general: return "general"
        case .devices: return "devices"
        case .passage: return "passage"
        case .snippets: return "snippets"
        case .sound: return "sound"
        case .update: return "update"
        case .about: return "about"
        default: return "-"
        }
    }

    var snippets: some View {
        Group {
            Section {
                Toggle(isOn: Binding(get: { m.snippetsOn }, set: { m.snippetsOn = $0; m.save(T("Setting saved")) })) {
                    Text(T("Text shortcuts"))
                    Text(T("Type ;mail then space: replaced by your address, in every app. The same on all your computers."))
                }
                LabeledContent {
                    TextField("", text: Binding(get: { m.snippetPrefix }, set: { m.snippetPrefix = $0 }))
                        .frame(width: 60)
                        .font(.body.monospaced())
                        .onSubmit { m.save(T("Setting saved")) }
                } label: {
                    Text(T("Prefix"))
                    Text(T("What you type before the keyword."))
                }
                Picker(T("Replace"), selection: Binding(get: { m.snippetTrigger }, set: { m.snippetTrigger = $0; m.save(T("Setting saved")) })) {
                    Text(T("Replace after a space")).tag("space")
                    Text(T("Replace right away")).tag("instant")
                }
            }
            Section {
                ForEach(Array(m.snips.enumerated()), id: \.element.id) { i, s in
                    HStack {
                        TextField(T("keyword"), text: Binding(get: { i < m.snips.count ? m.snips[i].key : "" }, set: { if i < m.snips.count { m.snips[i].key = $0 } }))
                            .font(.body.monospaced())
                            .frame(width: 110)
                            .onSubmit { m.saveSnips() }
                        TextField(T("text (empty = off)"), text: Binding(get: { i < m.snips.count ? m.snips[i].text : "" }, set: { if i < m.snips.count { m.snips[i].text = $0 } }))
                            .onSubmit { m.saveSnips() }
                        Button {
                            m.snips.removeAll { $0.id == s.id }
                            m.saveSnips()
                        } label: { Image(systemName: "minus.circle.fill").foregroundStyle(.secondary) }
                        .buttonStyle(.plain)
                    }
                }
                HStack {
                    Button(T("Add")) { m.snips.append(Snip(key: "", text: "")) }
                    Spacer()
                    Button(T("Save")) { m.saveSnips() }.buttonStyle(.borderedProminent)
                }
            } footer: {
                Text(T("{date} and {time} are replaced by the date and time.")).foregroundStyle(.secondary)
            }
        }
    }

    var sound: some View {
        Group {
            Section {
                Picker(selection: Binding(get: { m.soundIn }, set: { m.soundIn = $0; m.save(T("Setting saved")) })) {
                    Text(T("The computer I'm controlling")).tag("follow")
                    Text(T("All at the same time")).tag("always")
                    Text(T("Only this computer's sound")).tag("never")
                } label: {
                    Text(T("Sound from other computers"))
                    Text(T("What you hear in this computer's headset or speakers."))
                }
                .pickerStyle(.inline)
            }
            Section {
                Picker(selection: Binding(get: { m.soundOutDev }, set: { m.soundOutDev = $0; m.save(T("Setting saved")) })) {
                    Text(T("System default")).tag("")
                    ForEach(m.outDevs, id: \.self) { Text($0).tag($0) }
                } label: {
                    Text(T("Output for other computers' sound"))
                    Text(T("Headset or speakers where the other computers' sound plays."))
                }
                .anchor("sound_out", m)
                Picker(selection: Binding(get: { m.micDev }, set: { m.micDev = $0; m.save(T("Setting saved")) })) {
                    Text(T("System default")).tag("")
                    ForEach(m.inDevs, id: \.self) { Text($0).tag($0) }
                } label: {
                    Text(T("Microphone"))
                    Text(T("The one sent to the computer you're controlling."))
                }
                Toggle(isOn: Binding(get: { m.soundMute }, set: { m.soundMute = $0; m.save(T("Setting saved")) })) {
                    Text(T("Mute here when the sound goes elsewhere"))
                    Text(T("When this computer's sound goes to another one's headset, it's no longer heard here."))
                }
            }
            Section {
                Toggle(isOn: Binding(get: { m.soundShare }, set: { m.soundShare = $0; m.save(T("Setting saved")) })) {
                    Text(T("Share this computer's sound"))
                    Text(T("Others hear it when they control it (or all the time, as they choose)."))
                }
                Toggle(isOn: Binding(get: { m.micShare }, set: { m.micShare = $0; m.save(T("Setting saved")) })) {
                    Text(T("My microphone works on the controlled computer"))
                    Text(T("The other computer needs a virtual microphone: \"Traverse Micro\" on Mac (Settings › Sound), VB-Cable on Windows."))
                }
            }
            Section {
                LabeledContent {
                    if m.micInstalled {
                        Label(T("Installed"), systemImage: "checkmark.circle.fill").foregroundStyle(.green)
                    } else {
                        Button(T("Install…")) { _ = control("install-mic") }
                    }
                } label: {
                    Text(T("\"Traverse Micro\" virtual microphone"))
                    Text(T("The microphone of the computer controlling this one arrives here: pick \"Traverse Micro\" as the microphone in Discord, Zoom, FaceTime…"))
                }
            }
            Section {
                Text(m.audioText.isEmpty ? T("No sound is being shared right now.") : m.audioText).foregroundStyle(.secondary)
                Text(T("About 50 ms of delay: perfect for music, videos and calls.")).font(.caption).foregroundStyle(.secondary)
            }
        }
    }

    var passage: some View {
        Group {
            Section {
                if m.peers.isEmpty {
                    LabeledContent {
                        Button(T("Open")) { m.page = .devices }
                    } label: {
                        Text(T("Side of each computer"))
                        Text(T("Connect a computer in Devices first."))
                    }
                }
                ForEach(m.peers, id: \.code) { p in
                    Picker(selection: Binding(get: { p.edge }, set: { m.setEdge(p.code, $0) })) {
                        Text(T("Left")).tag("left")
                        Text(T("Right")).tag("right")
                        Text(T("Top")).tag("top")
                        Text(T("Bottom")).tag("bottom")
                    } label: {
                        Text(p.name)
                        Text(T("Side of each computer"))
                    }
                    .pickerStyle(.segmented)
                    VStack(alignment: .leading, spacing: 6) {
                        Text(T("Alignment: drag the handles to choose which part of the edge leads to this computer."))
                            .font(.caption).foregroundStyle(.secondary)
                            .anchor("span", m)
                        SpanEditor(edge: p.edge, span: m.span(p.code),
                                   change: { m.spanDrafts[p.code] = $0 },
                                   done: { m.setSpan(p.code, $0) })
                            .frame(height: 150)
                    }
                }
                LabeledContent {
                    HStack(spacing: 10) {
                        Slider(value: $m.hold, in: 0.2...10, step: 0.1, onEditingChanged: { editing in
                            if !editing { m.save(T("Duration saved")) }
                        })
                        .frame(width: 200)
                        Text(String(format: "%.1f s", m.hold).replacingOccurrences(of: ".", with: ","))
                            .monospacedDigit()
                            .frame(width: 48, alignment: .trailing)
                    }
                } label: {
                    Text(T("Push time"))
                    Text(T("How long to push against the edge before switching (0.2 to 10 s)."))
                }
            }
            Section {
                LabeledContent {
                    if m.screenAllowed {
                        Text(T("On")).foregroundStyle(.secondary)
                    } else {
                        Button(T("Allow")) { _ = control("screen-permission") }
                    }
                } label: {
                    Text(T("Distortion effect"))
                    Text(m.screenAllowed
                         ? T("The screen bends when switching from one computer to the other.")
                         : T("Needs the “Screen Recording” permission for Traverse. Otherwise, a simple glow is shown."))
                }
            }
            Section {
                LabeledContent {
                    HStack(spacing: 8) {
                        Text(m.recording && !m.recordingSwitch ? "…" : m.panicName)
                        if !m.recording && (m.panicMods != 3 || m.panicKey != 0x29) {
                            Button(T("Default")) { m.resetPanic() }
                        }
                        Button(m.recording && !m.recordingSwitch ? T("Cancel") : T("Change")) {
                            if m.recording { m.stopRecording() } else { m.startRecording() }
                        }
                    }
                } label: {
                    Text(T("Panic key"))
                    if !m.panicError.isEmpty {
                        Text(m.panicError).foregroundStyle(Color.red)
                    } else if m.recording {
                        Text(T("Press the new combination… (Esc alone to cancel)")).foregroundStyle(Color.accentColor)
                    } else {
                        Text(T("From any keyboard: every computer gets its own mouse back."))
                    }
                }
                LabeledContent {
                    HStack(spacing: 8) {
                        Toggle("", isOn: Binding(get: { m.switchOn }, set: { m.switchOn = $0; m.save(T("Setting saved")) })).labelsHidden()
                        Text(m.recordingSwitch ? "…" : m.switchName)
                        Button(m.recordingSwitch ? T("Cancel") : T("Change")) {
                            if m.recording { m.stopRecording() } else { m.startRecordingSwitch() }
                        }
                    }
                } label: {
                    Text(T("Shortcut to switch computer"))
                    Text(m.recordingSwitch ? T("Press the new combination… (Esc alone to cancel)") : T("Once: you go to the other computer. Again: you come back."))
                }
                .anchor("switch", m)
                Toggle(isOn: Binding(get: { m.locateMouse }, set: { m.locateMouse = $0; m.save(T("Setting saved")) })) {
                    Text(T("Where's my mouse?"))
                    Text(T("Shake the mouse: a circle shows where it is."))
                }
                .anchor("locate_mouse", m)
                LabeledContent {
                    EmptyView()
                } label: {
                    Text(T("Games"))
                    Text(T("Disabled when an app hides the mouse."))
                }
            }
            Section {
                Toggle(isOn: Binding(get: { m.shortcuts }, set: { m.shortcuts = $0; m.save(T("Setting saved")) })) {
                    Text(T("Translated shortcuts"))
                    Text(T("Using a PC keyboard on a Mac (or the other way round), shortcuts do the same thing."))
                }
                .anchor("shortcuts", m)
                if m.shortcuts {
                    DisclosureGroup(T("Converted shortcuts")) {
                        ForEach(shortcutList, id: \.0) { s in
                            LabeledContent(T(s.0)) { Text("→  " + T(s.1)).foregroundStyle(.secondary) }
                        }
                    }
                }
            }
            Section {
                Toggle(isOn: Binding(get: { m.blockFullscreen }, set: { m.blockFullscreen = $0; m.save(T("Setting saved")) })) {
                    Text(T("No switching in fullscreen"))
                    Text(T("Fullscreen games (Roblox, Valorant…) and videos: the mouse never switches computers."))
                }
                LabeledContent {
                    HStack(spacing: 8) {
                        TextField("", text: $m.exclude, prompt: Text("valorant, photoshop"))
                            .frame(width: 220)
                            .onSubmit { m.save(T("Excluded apps saved")) }
                        Button(T("Save")) { m.save(T("Excluded apps saved")) }
                    }
                } label: {
                    Text(T("Excluded apps"))
                    Text(T("Never switch while one of them is in front. Names separated by commas."))
                }
            }
        }
    }

    var update: some View {
        Section {
            LabeledContent(T("Installed version"), value: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")
            LabeledContent {
                Button(T("Check now")) { _ = control("update") }
            } label: {
                Text(T("Automatic updates"))
                Text(m.updateText.isEmpty ? T("Checked every hour.") : m.updateText)
            }
            if !m.avail.isEmpty {
                LabeledContent {
                    Button(T("Install")) {
                        m.installingSince = Date()
                        _ = control("install-update")
                    }
                    .buttonStyle(.borderedProminent)
                } label: {
                    Text(T("Do you want to install update {}?", m.avail))
                    Text(T("Traverse restarts by itself, it only takes a few seconds."))
                }
            }
            Toggle(isOn: Binding(get: { m.beta }, set: { m.beta = $0; m.save(T("Setting saved")) })) {
                Text(T("Experimental versions"))
                Text(T("Get new features before everyone else. They may have bugs."))
            }
        }
    }

    var about: some View {
        Group {
        Section {
            VStack(alignment: .leading, spacing: 6) {
                Text("Traverse").font(.title3.weight(.semibold))
                Text(T("One mouse and keyboard for several computers. Push the mouse against the chosen edge: it moves to the other screen."))
                    .foregroundStyle(.secondary)
            }
            .padding(.vertical, 4)
        }
        if !m.statsText.isEmpty {
            Section {
                LabeledContent(T("Statistics")) { EmptyView() }
                Text(m.statsText).foregroundStyle(.secondary)
            }
        }
        if !m.usageText.isEmpty {
            Section {
                LabeledContent(T("Time spent on each computer")) { EmptyView() }
                    .anchor("usage", m)
                Text(m.usageText).foregroundStyle(.secondary)
            }
        }
        Section {
            LabeledContent {
                HStack {
                    TextField(T("Profile name"), text: Binding(get: { m.newProfile }, set: { m.newProfile = $0 }))
                        .frame(width: 150)
                        .onSubmit { saveProfile() }
                    Button(T("Save")) { saveProfile() }
                        .disabled(m.newProfile.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            } label: {
                Text(T("Profiles"))
                Text(T("Save your current settings under a name, then come back to them in one click."))
            }
            .anchor("profiles", m)
            ForEach(m.profiles, id: \.self) { name in
                LabeledContent {
                    HStack {
                        Button(T("Delete")) { m.profileCommand("profile-delete=\(name)") }
                        Button(T("Apply")) { m.profileCommand("profile-apply=\(name)") }
                    }
                } label: {
                    Text(name)
                    if name == m.currentProfile { Text(T("Last applied")) }
                }
            }
        }
        Section {
            LabeledContent {
                HStack {
                    Button(T("Import…")) { _ = control("import-settings") }
                    Button(T("Export")) { _ = control("export-settings") }
                }
            } label: {
                Text(T("Settings"))
                Text(T("Keep a copy of your settings, or reuse another computer's."))
            }
        }
        Section {
            LabeledContent {
                Button(T("Uninstall…")) {
                    let a = NSAlert()
                    a.messageText = T("Uninstall Traverse from this computer?")
                    a.informativeText = T("Removes the app from this computer. Your settings are kept.")
                    a.addButton(withTitle: T("Uninstall…"))
                    a.addButton(withTitle: T("Cancel"))
                    if a.runModal() == .alertFirstButtonReturn { _ = control("uninstall") }
                }
            } label: {
                Text(T("Uninstall Traverse"))
                Text(T("Removes the app from this computer. Your settings are kept."))
            }
        }
        }
    }
}

// MARK: - Caméra envoyée à un autre ordinateur

/// Filme en 1280×720 et écrit chaque image JPEG sur la sortie standard, précédée de sa taille
/// (4 octets). Traverse l'arrête quand l'autre ordinateur ne s'en sert plus.
/// Codes de fin : 2 = macOS refuse la caméra, 3 = pas de caméra.
final class CameraSender: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
    private let session = AVCaptureSession()
    private let ci = CIContext()
    private let space = CGColorSpace(name: CGColorSpace.sRGB)!
    private let quality = [CIImageRepresentationOption(rawValue: kCGImageDestinationLossyCompressionQuality as String): 0.85]

    func run() -> Never {
        signal(SIGPIPE, SIG_DFL)  // Traverse fermé : on s'arrête aussi.
        let ok = DispatchSemaphore(value: 0)
        var allowed = false
        AVCaptureDevice.requestAccess(for: .video) { allowed = $0; ok.signal() }
        ok.wait()
        guard allowed else { exit(2) }
        // La caméra du Mac d'abord : macOS peut proposer celle de l'iPhone par défaut.
        guard let cam = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: .unspecified) ?? AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: cam), session.canAddInput(input) else { exit(3) }
        session.addInput(input)
        session.sessionPreset = session.canSetSessionPreset(.hd1280x720) ? .hd1280x720 : .high
        let out = AVCaptureVideoDataOutput()
        out.alwaysDiscardsLateVideoFrames = true
        out.setSampleBufferDelegate(self, queue: DispatchQueue(label: "camera"))
        guard session.canAddOutput(out) else { exit(3) }
        session.addOutput(out)
        session.startRunning()
        guard session.isRunning else { exit(3) }
        dispatchMain()
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard let px = CMSampleBufferGetImageBuffer(sample),
              let jpg = ci.jpegRepresentation(of: CIImage(cvPixelBuffer: px), colorSpace: space, options: quality) else { return }
        var n = UInt32(jpg.count).littleEndian
        FileHandle.standardOutput.write(Data(bytes: &n, count: 4) + jpg)
    }
}

// MARK: - Aperçu de l'écran d'un autre ordinateur

let viewerArgs: (String, String)? = {
    let a = CommandLine.arguments
    guard let i = a.firstIndex(of: "--viewer"), i + 2 < a.count else { return nil }
    return (a[i + 1], a[i + 2])
}()

final class ViewerModel: ObservableObject {
    @Published var image: NSImage?
    private var seen: Date?
    private var timer: Timer?
    let path: String

    init(path: String) {
        self.path = path
        timer = Timer.scheduledTimer(withTimeInterval: path.hasSuffix(".jpg") ? 0.03 : 0.3, repeats: true) { [weak self] _ in self?.reload() }
    }

    func reload() {
        let m = (try? FileManager.default.attributesOfItem(atPath: path)[.modificationDate]) as? Date
        guard let m, m != seen, let img = NSImage(contentsOfFile: path) else { return }
        seen = m
        if image == nil { fit(img) }
        image = img
        bare()
    }
}

/// Fenêtre à la forme exacte de l'image, sans barre visible : rien d'autre que l'écran quand on la
/// partage. Discord la filme à sa taille réelle : en direct, elle s'ouvre donc en grand.
func fit(_ img: NSImage) {
    guard let w = NSApp.windows.first(where: { $0.styleMask.contains(.titled) }), let rep = img.representations.first,
          rep.pixelsWide > 0, rep.pixelsHigh > 0, let sc = (w.screen ?? NSScreen.main)?.visibleFrame else { return }
    let ratio = CGFloat(rep.pixelsWide) / CGFloat(rep.pixelsHigh)
    w.styleMask.insert(.fullSizeContentView)
    w.isMovableByWindowBackground = true
    w.contentAspectRatio = NSSize(width: ratio, height: 1)
    showButtons(false, w)
    let live = viewerArgs?.0.hasSuffix(".jpg") ?? false
    let width = live ? min(sc.width, sc.height * ratio) : 720
    let size = NSSize(width: width, height: width / ratio)
    w.setFrame(NSRect(x: sc.midX - size.width / 2, y: sc.midY - size.height / 2, width: size.width, height: size.height), display: true)
}

/// SwiftUI remet la barre de titre à chaque mise à jour : on la recache.
func bare() {
    DispatchQueue.main.async {
        guard let w = NSApp.windows.first(where: { $0.styleMask.contains(.titled) }) else { return }
        if w.titleVisibility != .hidden { w.titleVisibility = .hidden }
        if !w.titlebarAppearsTransparent { w.titlebarAppearsTransparent = true }
    }
}

func showButtons(_ on: Bool, _ w: NSWindow?) {
    for b in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] { w?.standardWindowButton(b)?.isHidden = !on }
}

struct ViewerView: View {
    let path: String
    let name: String
    @StateObject private var model: ViewerModel

    init(path: String, name: String) {
        self.path = path
        self.name = name
        _model = StateObject(wrappedValue: ViewerModel(path: path))
    }

    var body: some View {
        ZStack {
            Color.black
            if let img = model.image {
                Image(nsImage: img).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
            } else {
                Text(T("Connecting to the screen…")).foregroundStyle(.secondary)
            }
        }
        .frame(minWidth: 360, idealWidth: 720, maxWidth: .infinity, minHeight: 220, idealHeight: 450, maxHeight: .infinity)
        .ignoresSafeArea()
        // Les boutons de la fenêtre n'apparaissent que sous la souris.
        .onHover { on in showButtons(on || model.image == nil, NSApp.windows.first { $0.styleMask.contains(.titled) }) }
        .navigationTitle(T("{}'s screen", name))
    }
}

// MARK: - QR code pour le téléphone

let qrArg: String? = {
    let a = CommandLine.arguments
    guard let i = a.firstIndex(of: "--qr"), i + 1 < a.count else { return nil }
    return a[i + 1]
}()

func qrImage(_ text: String) -> NSImage? {
    guard let f = CIFilter(name: "CIQRCodeGenerator") else { return nil }
    f.setValue(Data(text.utf8), forKey: "inputMessage")
    f.setValue("M", forKey: "inputCorrectionLevel")
    guard let out = f.outputImage?.transformed(by: CGAffineTransform(scaleX: 12, y: 12)) else { return nil }
    let rep = NSCIImageRep(ciImage: out)
    let img = NSImage(size: rep.size)
    img.addRepresentation(rep)
    return img
}

/// Ouverture de la fenêtre = début du partage (fermé au bout de 10 minutes).
let qrOpened = Date()
/// Appli du téléphone : adresse permanente, pas de compte à rebours.
let qrApp = CommandLine.arguments.contains("--app")

struct QRView: View {
    let url: String

    var body: some View {
        VStack(spacing: 14) {
            Text(T("Scan with your phone's camera")).font(.title3.weight(.semibold))
            TimelineView(.periodic(from: .now, by: 1)) { ctx in
                let left = qrApp ? 1 : max(0, 600 - Int(ctx.date.timeIntervalSince(qrOpened)))
                VStack(spacing: 14) {
                    if qrApp {
                        Text(T("Open the page, then Share › Add to Home Screen. Same Wi-Fi as this computer.")).foregroundStyle(.secondary).multilineTextAlignment(.center)
                    } else if left > 0 {
                        Text(T("Same Wi-Fi as this computer. {} left.", String(format: "%d:%02d", left / 60, left % 60)))
                            .foregroundStyle(.secondary).monospacedDigit()
                    } else {
                        Text(T("Expired: send again from the icon menu.")).foregroundStyle(.orange)
                    }
                    if let img = qrImage(url) {
                        Image(nsImage: img)
                            .interpolation(.none)
                            .resizable()
                            .frame(width: 240, height: 240)
                            .padding(14)
                            .background(Color.white, in: RoundedRectangle(cornerRadius: 16))
                            .opacity(left > 0 ? 1 : 0.2)
                    }
                }
            }
            Text(url).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
            Button(T("Close")) { NSApp.terminate(nil) }.keyboardShortcut(.defaultAction)
        }
        .padding(28)
        .frame(width: 360)
        .navigationTitle(T("Send to phone"))
    }
}

// MARK: - Repère d'un réglage (« Régler » dans les nouveautés)

extension View {
    /// Identifiant pour descendre jusqu'à ce réglage, et surlignage quand on y est mené.
    func anchor(_ key: String, _ m: Model) -> some View {
        self.id(key)
            .background(RoundedRectangle(cornerRadius: 8)
                .fill(Color.accentColor.opacity(m.focus == key ? 0.22 : 0))
                .padding(-6)
                .animation(.easeInOut(duration: 0.4), value: m.focus))
    }
}

// MARK: - Éditeur de disposition (partie du bord qui mène à un ordinateur)

struct SpanEditor: View {
    let edge: String
    let span: (Double, Double)
    let change: ((Double, Double)) -> Void
    let done: ((Double, Double)) -> Void

    var body: some View {
        GeometryReader { geo in
            let screen = CGRect(x: geo.size.width / 2 - 85, y: geo.size.height / 2 - 50, width: 170, height: 100)
            let vertical = edge == "left" || edge == "right"
            let at: (Double) -> CGPoint = { f in
                switch edge {
                case "right": return CGPoint(x: screen.maxX, y: screen.minY + f * screen.height)
                case "left": return CGPoint(x: screen.minX, y: screen.minY + f * screen.height)
                case "top": return CGPoint(x: screen.minX + f * screen.width, y: screen.minY)
                default: return CGPoint(x: screen.minX + f * screen.width, y: screen.maxY)
                }
            }
            let a = at(span.0), b = at(span.1)
            let other: CGRect = {
                switch edge {
                case "right": return CGRect(x: a.x + 6, y: a.y, width: 40, height: b.y - a.y)
                case "left": return CGRect(x: a.x - 46, y: a.y, width: 40, height: b.y - a.y)
                case "top": return CGRect(x: a.x, y: a.y - 46, width: b.x - a.x, height: 40)
                default: return CGRect(x: a.x, y: a.y + 6, width: b.x - a.x, height: 40)
                }
            }()
            ZStack(alignment: .topLeading) {
                RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.12))
                    .frame(width: screen.width, height: screen.height).position(x: screen.midX, y: screen.midY)
                Text(T("This screen")).font(.caption).foregroundStyle(.secondary).position(x: screen.midX, y: screen.midY)
                RoundedRectangle(cornerRadius: 6).fill(Color.accentColor.opacity(0.25))
                    .frame(width: other.width, height: other.height).position(x: other.midX, y: other.midY)
                Path { p in p.move(to: a); p.addLine(to: b) }.stroke(Color.accentColor, lineWidth: 4)
                ForEach(0..<2, id: \.self) { i in
                    let c = i == 0 ? a : b
                    Circle().fill(Color.accentColor).frame(width: 15, height: 15).position(c)
                        .gesture(DragGesture(minimumDistance: 0)
                            .onChanged { g in change(moved(i, g.location, screen, vertical)) }
                            .onEnded { g in done(moved(i, g.location, screen, vertical)) })
                }
            }
        }
    }

    func moved(_ i: Int, _ loc: CGPoint, _ screen: CGRect, _ vertical: Bool) -> (Double, Double) {
        let f = min(1, max(0, vertical ? (loc.y - screen.minY) / screen.height : (loc.x - screen.minX) / screen.width))
        return i == 0 ? (min(f, span.1 - 0.1), span.1) : (span.0, max(f, span.0 + 0.1))
    }
}

// MARK: - Bulle de notification (au style de Traverse, avec son logo)

let toastText: String? = {
    let a = CommandLine.arguments
    guard let i = a.firstIndex(of: "--toast"), i + 1 < a.count else { return nil }
    return a[i + 1]
}()

struct ToastView: View {
    let text: String

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            Image(nsImage: NSApp.applicationIconImage)
                .resizable()
                .frame(width: 38, height: 38)
            VStack(alignment: .leading, spacing: 2) {
                Text("Traverse").font(.system(size: 13, weight: .semibold))
                Text(text).font(.system(size: 13)).foregroundStyle(.secondary).lineLimit(3)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
        .frame(width: 350, alignment: .leading)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 18, style: .continuous).stroke(Color.primary.opacity(0.08)))
        .contentShape(Rectangle())
        .onTapGesture { NSApp.terminate(nil) }
    }
}

// MARK: - Étagère

let shelfMode = CommandLine.arguments.contains("--shelf")

final class ShelfModel: ObservableObject {
    @Published var items: [URL] = []
    @Published var peers: [(code: String, name: String)] = []
    let file = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Application Support/Traverse/shelf.txt")
    var timer: Timer?

    init() {
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        items = text.split(separator: "\n").map { URL(fileURLWithPath: String($0)) }
            .filter { FileManager.default.fileExists(atPath: $0.path) }
        poll()
        timer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in self?.poll() }
    }

    func poll() {
        DispatchQueue.global(qos: .utility).async {
            let reply = control("status", wantReply: true) ?? ""
            var list: [(code: String, name: String)] = []
            for line in reply.split(separator: "\n") where line.hasPrefix("peer=") {
                let d = line.dropFirst(5).split(separator: "|", maxSplits: 3).map(String.init)
                if d.count == 4 && d[2] == "1" { list.append((code: d[1], name: d[3])) }
            }
            DispatchQueue.main.async {
                if list.map({ $0.code }) != self.peers.map({ $0.code }) { self.peers = list }
            }
        }
    }

    func save() {
        try? items.map { $0.path }.joined(separator: "\n").write(to: file, atomically: true, encoding: .utf8)
    }

    func add(_ url: URL) {
        if !items.contains(url) { items.append(url); save() }
    }

    func remove(_ url: URL) {
        items.removeAll { $0 == url }
        save()
    }
}

struct ShelfView: View {
    @ObservedObject var s: ShelfModel

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if s.items.isEmpty {
                Spacer()
                Text(T("Drag files here to keep them at hand."))
                    .foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: .infinity)
                Spacer()
            } else {
                List(s.items, id: \.self) { url in
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Image(nsImage: NSWorkspace.shared.icon(forFile: url.path)).resizable().frame(width: 22, height: 22)
                            Text(url.lastPathComponent).lineLimit(1).truncationMode(.middle)
                        }
                        .onDrag { NSItemProvider(contentsOf: url) ?? NSItemProvider() }
                        HStack {
                            ForEach(s.peers, id: \.code) { p in
                                Button(T("To {}", p.name)) { _ = control("shelf-send=\(p.code)|\(url.path)") }
                            }
                            Button(T("Open")) { NSWorkspace.shared.open(url) }
                            Button(T("Remove")) { s.remove(url) }
                        }
                        .controlSize(.small)
                    }
                    .padding(.vertical, 4)
                }
            }
        }
        .padding(12)
        .frame(width: 300, height: 420)
        .onDrop(of: [UTType.fileURL], isTargeted: nil) { providers in
            for p in providers {
                _ = p.loadObject(ofClass: URL.self) { url, _ in
                    if let url { DispatchQueue.main.async { s.add(url) } }
                }
            }
            return true
        }
        .navigationTitle(T("Shelf"))
    }
}

let shelfModel: ShelfModel? = shelfMode ? ShelfModel() : nil

// MARK: - Chercher un fichier sur un autre ordinateur

let searchArgs: (String, String)? = {
    let a = CommandLine.arguments
    guard let i = a.firstIndex(of: "--search"), i + 2 < a.count else { return nil }
    return (a[i + 1], a[i + 2])
}()

final class SearchModel: ObservableObject {
    @Published var query = ""
    @Published var asked = false
    @Published var searching = false
    @Published var found: [String] = []
    @Published var fetched: Set<String> = []
    let id: String
    var timer: Timer?

    init(id: String) {
        self.id = id
        timer = Timer.scheduledTimer(withTimeInterval: 0.4, repeats: true) { [weak self] _ in self?.poll() }
    }

    func poll() {
        DispatchQueue.global(qos: .userInitiated).async {
            let reply = control("status", wantReply: true) ?? ""
            var busy = false
            var list: [String] = []
            for line in reply.split(separator: "\n") {
                let parts = line.split(separator: "=", maxSplits: 1).map(String.init)
                guard parts.count == 2 else { continue }
                if parts[0] == "searching" { busy = parts[1] == "1" }
                if parts[0] == "found" { list.append(parts[1]) }
            }
            DispatchQueue.main.async {
                if self.searching != busy { self.searching = busy }
                if self.found != list { self.found = list }
            }
        }
    }

    func search() {
        let q = query.trimmingCharacters(in: .whitespaces)
        guard !q.isEmpty else { return }
        _ = control("search=\(id)|\(q)")
        asked = true
        searching = true
        found = []
    }

    func fetch(_ path: String) {
        _ = control("fetch=\(id)|\(path)")
        fetched.insert(path)
    }
}

struct SearchView: View {
    @ObservedObject var s: SearchModel
    let name: String

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                TextField(T("File name"), text: Binding(get: { s.query }, set: { s.query = $0 }))
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { s.search() }
                Button(T("Search")) { s.search() }.keyboardShortcut(.defaultAction)
            }
            Text(!s.asked ? T("Type part of the name, then Enter.")
                 : s.searching ? T("Searching…")
                 : s.found.isEmpty ? T("No files found.")
                 : T("Click Get: the file arrives in Downloads."))
                .font(.caption).foregroundStyle(.secondary)
            List(s.found, id: \.self) { path in
                HStack {
                    VStack(alignment: .leading) {
                        Text((path as NSString).lastPathComponent)
                        Text((path as NSString).deletingLastPathComponent).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                    }
                    Spacer()
                    Button(s.fetched.contains(path) ? T("Requested") : T("Get")) { s.fetch(path) }
                        .disabled(s.fetched.contains(path))
                }
            }
        }
        .padding(20)
        .frame(width: 540, height: 480)
        .navigationTitle(T("Search on {}", name))
    }
}

let searchModel: SearchModel? = searchArgs.map { SearchModel(id: $0.0) }

// MARK: - Fenêtre de transfert

let transfersMode = CommandLine.arguments.contains("--transfers")

struct Xfer: Identifiable {
    let id: String
    let sending: Bool
    let state: Int
    let done: Double
    let total: Double
    let rate: Double
    let count: Int
    let path: String
    let name: String
}

/// "12,3 Mo", "850 Ko"…
func humanSize(_ b: Double) -> String {
    let (v, unit) = b >= 1e9 ? (b / 1e9, "Go") : (b >= 1e6 ? (b / 1e6, "Mo") : (b / 1e3, "Ko"))
    let s = v >= 100 ? String(format: "%.0f", v) : String(format: "%.1f", v)
    return s.replacingOccurrences(of: ".", with: ",") + " " + unit
}

final class TransferModel: ObservableObject {
    @Published var xfers: [Xfer] = []
    private var seen = false
    private var emptySince: Date?
    private var timer: Timer?
    private var busy = false

    init() {
        timer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in self?.poll() }
    }

    func poll() {
        if busy { return }
        busy = true
        DispatchQueue.global(qos: .userInitiated).async {
            let reply = control("status", wantReply: true) ?? ""
            var list: [Xfer] = []
            for line in reply.split(separator: "\n") where line.hasPrefix("xfer=") {
                let d = line.dropFirst(5).split(separator: "|", maxSplits: 8, omittingEmptySubsequences: false).map(String.init)
                guard d.count == 9 else { continue }
                list.append(Xfer(id: d[0], sending: d[1] == "1", state: Int(d[2]) ?? 0, done: Double(d[3]) ?? 0,
                                 total: Double(d[4]) ?? 0, rate: Double(d[5]) ?? 0, count: Int(d[6]) ?? 0, path: d[7], name: d[8]))
            }
            DispatchQueue.main.async {
                self.busy = false
                self.xfers = list
                if list.isEmpty {
                    let t = self.emptySince ?? Date()
                    self.emptySince = t
                    let waited = Date().timeIntervalSince(t)
                    if (self.seen && waited > 0.6) || waited > 6 { NSApp.terminate(nil) }
                } else {
                    self.seen = true
                    self.emptySince = nil
                }
            }
        }
    }
}

struct TransferRow: View {
    let x: Xfer

    var head: String {
        switch (x.sending, x.state) {
        case (true, 0): return T("Sending")
        case (true, 1): return T("Sent")
        case (false, 0): return T("Receiving")
        case (false, 1): return T("Received")
        default: return T("Transfer interrupted")
        }
    }

    var detail: String {
        guard x.total > 0 else { return humanSize(x.done) }
        if x.state == 0 && x.rate > 0 {
            let left = Int((x.total - x.done) / max(x.rate, 1))
            let eta = left >= 60 ? "\(left / 60 + 1) min" : "\(max(left, 1)) s"
            return T("{} of {}, {}/s, {} left", humanSize(x.done), humanSize(x.total), humanSize(x.rate), eta)
        }
        return T("{} of {}", humanSize(x.done), humanSize(x.total))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(head).font(.caption).foregroundStyle(x.state == 2 ? Color.red : Color.secondary)
            HStack {
                Text(x.name.isEmpty ? T("Files") : x.name).font(.headline).lineLimit(1).truncationMode(.middle)
                Spacer()
                if !x.sending && x.state == 1 && !x.path.isEmpty {
                    Button(T("Show")) { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: x.path)]) }
                }
            }
            if x.total > 0 || x.state != 0 {
                ProgressView(value: x.total > 0 ? min(x.done / x.total, 1) : 1)
                    .tint(x.state == 2 ? .red : (x.state == 1 ? .green : .accentColor))
            } else {
                ProgressView().progressViewStyle(.linear)
            }
            Text(detail).font(.caption).foregroundStyle(.secondary)
        }
    }
}

struct TransferView: View {
    @StateObject private var t = TransferModel()

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Array(t.xfers.reversed().prefix(2))) { x in TransferRow(x: x) }
            if t.xfers.count > 2 {
                Text(T("And {} more", String(t.xfers.count - 2))).font(.caption).foregroundStyle(.secondary)
            }
            if t.xfers.isEmpty { ProgressView().progressViewStyle(.linear) }
        }
        .padding(16)
        .frame(width: 360)
        .onAppear {
            // Petite fenêtre flottante en bas à droite, sans plein écran.
            DispatchQueue.main.async {
                guard let w = NSApp.windows.first(where: { $0.isVisible }) else { return }
                w.title = T("Transfers")
                w.level = .floating
                w.styleMask.remove([.resizable, .miniaturizable])
                w.collectionBehavior.insert(.canJoinAllSpaces)
                if let f = NSScreen.main?.visibleFrame {
                    w.setFrameOrigin(NSPoint(x: f.maxX - w.frame.width - 20, y: f.minY + 20))
                }
            }
        }
    }
}

// MARK: - Application

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    func applicationWillFinishLaunching(_ notification: Notification) {
        // Bulle : pas d'icône dans le Dock, et on ne prend pas la main.
        if toastText != nil { NSApp.setActivationPolicy(.accessory) }
    }

    // La fenêtre des transferts (en bas à droite) partage cette fenêtre : macOS en gardait la
    // place. Les réglages, le QR code et l'aperçu s'ouvrent au centre, devant.
    func applicationDidFinishLaunching(_ notification: Notification) {
        guard !transfersMode else { return }
        if toastText != nil {
            DispatchQueue.main.async {
                guard let w = NSApp.windows.first, let sc = NSScreen.main?.visibleFrame else { return }
                w.styleMask = [.borderless]
                w.isOpaque = false
                w.backgroundColor = .clear
                w.hasShadow = true
                w.level = .statusBar
                w.collectionBehavior = [.canJoinAllSpaces, .stationary, .ignoresCycle]
                w.setFrameOrigin(NSPoint(x: sc.maxX - w.frame.width - 10, y: sc.maxY - w.frame.height - 10))
                w.alphaValue = 0
                w.orderFrontRegardless()
                NSAnimationContext.runAnimationGroup { $0.duration = 0.2; w.animator().alphaValue = 1 }
                DispatchQueue.main.asyncAfter(deadline: .now() + 4.5) {
                    NSAnimationContext.runAnimationGroup({ $0.duration = 0.35; w.animator().alphaValue = 0 }) {
                        NSApp.terminate(nil)
                    }
                }
            }
            return
        }
        if shelfMode {
            DispatchQueue.main.async {
                if let w = NSApp.windows.first, let sc = NSScreen.main?.visibleFrame {
                    w.level = .floating
                    w.setFrameOrigin(NSPoint(x: sc.maxX - w.frame.width - 12, y: sc.midY - w.frame.height / 2))
                }
                NSApp.activate(ignoringOtherApps: true)
            }
            return
        }
        DispatchQueue.main.async {
            NSApp.windows.first?.center()
            NSApp.activate(ignoringOtherApps: true)
        }
    }
}

@main
struct TraverseSettingsApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var delegate
    @StateObject private var model = Model()

    init() {
        if CommandLine.arguments.contains("--camera") { CameraSender().run() }
        // Sinon macOS prend nos arguments (nom de l'ordinateur…) pour des fichiers à ouvrir, et
        // la fenêtre ne s'affiche pas.
        UserDefaults.standard.register(defaults: ["NSTreatUnknownArgumentsAsOpen": "NO"])
    }

    var body: some Scene {
        Window("Traverse — \(T("Settings"))", id: "settings") {
            if let t = toastText {
                ToastView(text: t)
            } else if let (path, name) = viewerArgs {
                ViewerView(path: path, name: name)
            } else if let sh = shelfModel {
                ShelfView(s: sh)
            } else if let (_, name) = searchArgs, let sm = searchModel {
                SearchView(s: sm, name: name)
            } else if let url = qrArg {
                QRView(url: url)
            } else if transfersMode {
                TransferView()
            } else {
                ContentView()
                    .environmentObject(model)
            }
        }
        // La fenêtre prend la taille du contenu : étroite pour l'assistant, large pour les réglages.
        .windowResizability(.contentSize)
    }
}
