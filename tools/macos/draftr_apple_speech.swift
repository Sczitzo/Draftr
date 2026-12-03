// Native macOS 26+ SpeechAnalyzer / SpeechTranscriber persistent helper for Draftr.
// Pure Apple OS frameworks only (Foundation, Speech, AVFoundation) — zero Python or third-party libs.

import AVFoundation
import Darwin
import Foundation
import Speech

private struct Request: Decodable {
    let cmd: String?
    let wav: String?
    let locale: String?
    let vocab: VocabField?
}

private enum VocabField: Decodable {
    case list([String])
    case string(String)

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let arr = try? c.decode([String].self) {
            self = .list(arr)
        } else if let str = try? c.decode(String.self) {
            self = .string(str)
        } else {
            self = .list([])
        }
    }

    var terms: [String] {
        switch self {
        case .list(let arr):
            return arr
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
        case .string(let s):
            return s
                .components(separatedBy: CharacterSet(charactersIn: ",\r\n;"))
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
        }
    }
}

private struct ProbeResponse: Encodable {
    let ok: Bool
    let available: Bool
    let locale: String
    let installed: Bool
    let status: String
    let error: String?
}

private struct ReadyResponse: Encodable {
    let ok: Bool
    let ready: Bool
    let locale: String
    let ms: Int
}

private struct TranscribeResponse: Encodable {
    let ok: Bool
    let text: String?
    let locale: String?
    let ms: Int
    let error: String?
}

private func writeJSONLine<T: Encodable>(_ value: T) {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.withoutEscapingSlashes]
    guard let data = try? encoder.encode(value) else {
        let fallback = "{\"ok\":false,\"error\":\"failed to encode JSON response\"}\n"
        FileHandle.standardOutput.write(Data(fallback.utf8))
        return
    }
    var out = data
    out.append(0x0A)
    FileHandle.standardOutput.write(out)
}

private func writeErrorLine(_ message: String, ms: Int = 0) {
    writeJSONLine(TranscribeResponse(ok: false, text: nil, locale: nil, ms: ms, error: message))
}

private func elapsedMs(since start: DispatchTime) -> Int {
    let nanos = DispatchTime.now().uptimeNanoseconds - start.uptimeNanoseconds
    return Int(nanos / 1_000_000)
}

@available(macOS 26.0, *)
private func statusString(_ status: AssetInventory.Status) -> String {
    switch status {
    case .unsupported: return "unsupported"
    case .downloading: return "downloading"
    case .supported: return "supported"
    case .installed: return "installed"
    @unknown default: return "unknown"
    }
}

/// Canonical regional locale defaults when Draftr passes a bare 2-letter language code (e.g. `"en"`).
private let defaultRegionForLanguage: [String: String] = [
    "en": "en-US",
    "fr": "fr-FR",
    "de": "de-DE",
    "es": "es-ES",
    "pt": "pt-BR",
    "zh": "zh-CN",
    "ja": "ja-JP",
    "ko": "ko-KR",
    "it": "it-IT",
    "nl": "nl-NL",
    "ru": "ru-RU",
    "ar": "ar-SA",
    "hi": "hi-IN",
]

@available(macOS 26.0, *)
private final class LocaleCache {
    private var resolved: [String: Locale] = [:]
    private var ensured: Set<String> = []

    func resolve(_ raw: String?) async -> Locale? {
        let trimmed = (raw ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let key = trimmed.isEmpty ? "auto" : trimmed
        if let cached = resolved[key] {
            return cached
        }

        let lower = key.lowercased()
        let picked: Locale?
        if lower == "auto" {
            if let cur = await SpeechTranscriber.supportedLocale(equivalentTo: Locale.current) {
                picked = cur
            } else {
                picked = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: "en-US"))
            }
        } else if !lower.contains("-") && !lower.contains("_") {
            let curLang = Locale.current.language.languageCode?.identifier.lowercased()
            if curLang == lower,
               let cur = await SpeechTranscriber.supportedLocale(equivalentTo: Locale.current)
            {
                picked = cur
            } else if let canonical = defaultRegionForLanguage[lower],
                      let eq = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: canonical))
            {
                picked = eq
            } else {
                let installed = await SpeechTranscriber.installedLocales
                if let match = installed.first(where: {
                    $0.language.languageCode?.identifier.lowercased() == lower
                }) {
                    picked = match
                } else {
                    picked = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: trimmed))
                }
            }
        } else {
            picked = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: trimmed))
        }

        if let picked {
            resolved[key] = picked
        }
        return picked
    }

    func ensureAssets(for locale: Locale) async throws -> AssetInventory.Status {
        let id = locale.identifier
        let transcriber = SpeechTranscriber(locale: locale, preset: .transcription)
        let initial = await AssetInventory.status(forModules: [transcriber])
        if initial == .unsupported {
            throw NSError(
                domain: "DraftrAppleSpeech",
                code: 2,
                userInfo: [NSLocalizedDescriptionKey: "Apple SpeechTranscriber does not support locale '\(id)'"]
            )
        }
        if ensured.contains(id) && initial == .installed {
            return .installed
        }
        if initial < .installed {
            if let req = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
                try await req.downloadAndInstall()
            }
        }
        let after = await AssetInventory.status(forModules: [transcriber])
        if after == .installed {
            ensured.insert(id)
        }
        return after
    }
}

@available(macOS 26.0, *)
private func warmUp(locale: Locale) async throws {
    let transcriber = SpeechTranscriber(locale: locale, preset: .transcription)
    let analyzer = SpeechAnalyzer(
        modules: [transcriber],
        options: SpeechAnalyzer.Options(priority: .userInitiated, modelRetention: .processLifetime)
    )
    let format = AVAudioFormat(
        commonFormat: .pcmFormatFloat32,
        sampleRate: 16_000,
        channels: 1,
        interleaved: false
    )!
    let targetFormat = await SpeechAnalyzer.bestAvailableAudioFormat(
        compatibleWith: [transcriber],
        considering: format
    ) ?? format
    try await analyzer.prepareToAnalyze(in: targetFormat)
    if let buf = AVAudioPCMBuffer(pcmFormat: targetFormat, frameCapacity: 4_000) {
        buf.frameLength = 4_000
        let (stream, continuation) = AsyncStream.makeStream(of: AnalyzerInput.self)
        continuation.yield(AnalyzerInput(buffer: buf))
        continuation.finish()
        async let drain: Void = {
            for try await _ in transcriber.results {}
        }()
        try await analyzer.start(inputSequence: stream)
        try await analyzer.finalizeAndFinishThroughEndOfInput()
        try await drain
    }
}

@available(macOS 26.0, *)
private func transcribeFile(
    wavPath: String,
    locale: Locale,
    vocab: [String]
) async throws -> String {
    let url = URL(fileURLWithPath: wavPath)
    guard FileManager.default.fileExists(atPath: url.path) else {
        throw NSError(
            domain: "DraftrAppleSpeech",
            code: 3,
            userInfo: [NSLocalizedDescriptionKey: "audio file not found: \(wavPath)"]
        )
    }

    let audioFile = try AVAudioFile(forReading: url)
    let transcriber = SpeechTranscriber(locale: locale, preset: .transcription)
    let analyzer = SpeechAnalyzer(
        modules: [transcriber],
        options: SpeechAnalyzer.Options(priority: .userInitiated, modelRetention: .processLifetime)
    )

    if !vocab.isEmpty {
        let ctx = AnalysisContext()
        ctx.contextualStrings[.general] = Array(vocab.prefix(200))
        try await analyzer.setContext(ctx)
    }

    try await analyzer.prepareToAnalyze(in: audioFile.processingFormat)

    async let transcriptTask: String = {
        var combined = ""
        for try await result in transcriber.results {
            if result.isFinal {
                combined += String(result.text.characters)
            }
        }
        return combined.trimmingCharacters(in: .whitespacesAndNewlines)
    }()

    let _ = try await analyzer.analyzeSequence(from: audioFile)
    try await analyzer.finalizeAndFinishThroughEndOfInput()
    return try await transcriptTask
}

private func stdinLineStream() -> AsyncStream<String> {
    AsyncStream { continuation in
        let queue = DispatchQueue(label: "draftr.apple.speech.stdin", qos: .userInitiated)
        queue.async {
            while let line = readLine(strippingNewline: true) {
                continuation.yield(line)
            }
            continuation.finish()
        }
    }
}

private enum Mode {
    case probe
    case ensureAssets
    case serve
    case transcribe(String)
}

private struct ParsedArgs {
    var mode: Mode = .serve
    var locale: String = "en-US"
    var vocab: [String] = []
}

private func parseArgs(_ args: [String]) -> ParsedArgs {
    var parsed = ParsedArgs()
    var i = 1
    while i < args.count {
        let arg = args[i]
        switch arg {
        case "--probe":
            parsed.mode = .probe
        case "--ensure-assets":
            parsed.mode = .ensureAssets
        case "--serve":
            parsed.mode = .serve
        case "--transcribe":
            if i + 1 < args.count {
                i += 1
                parsed.mode = .transcribe(args[i])
            }
        case "--locale":
            if i + 1 < args.count {
                i += 1
                parsed.locale = args[i]
            }
        case "--vocab":
            if i + 1 < args.count {
                i += 1
                parsed.vocab = VocabField.string(args[i]).terms
            }
        default:
            break
        }
        i += 1
    }
    return parsed
}

@main
struct DraftrAppleSpeechCLI {
    static func main() async {
        // Ensure line-buffered stdout/stderr when piped.
        setvbuf(stdout, nil, _IOLBF, 0)
        setvbuf(stderr, nil, _IOLBF, 0)

        let parsed = parseArgs(CommandLine.arguments)

        guard #available(macOS 26.0, *) else {
            writeJSONLine(ProbeResponse(
                ok: false,
                available: false,
                locale: parsed.locale,
                installed: false,
                status: "unsupported",
                error: "Apple SpeechAnalyzer requires macOS 26 or newer"
            ))
            exit(1)
        }

        let cache = LocaleCache()

        switch parsed.mode {
        case .probe:
            guard SpeechTranscriber.isAvailable else {
                writeJSONLine(ProbeResponse(
                    ok: false,
                    available: false,
                    locale: parsed.locale,
                    installed: false,
                    status: "unavailable",
                    error: "Apple SpeechTranscriber is unavailable on this Mac"
                ))
                exit(1)
            }
            guard let locale = await cache.resolve(parsed.locale) else {
                writeJSONLine(ProbeResponse(
                    ok: false,
                    available: true,
                    locale: parsed.locale,
                    installed: false,
                    status: "unsupported",
                    error: "Locale '\(parsed.locale)' is not supported by Apple SpeechTranscriber"
                ))
                exit(1)
            }
            let transcriber = SpeechTranscriber(locale: locale, preset: .transcription)
            let status = await AssetInventory.status(forModules: [transcriber])
            let installedLocales = await SpeechTranscriber.installedLocales
            let isInstalled = status == .installed || installedLocales.contains(where: {
                $0.identifier == locale.identifier
            })
            writeJSONLine(ProbeResponse(
                ok: status != .unsupported,
                available: true,
                locale: locale.identifier,
                installed: isInstalled,
                status: statusString(status),
                error: status == .unsupported ? "Locale '\(locale.identifier)' is unsupported" : nil
            ))
            exit(status == .unsupported ? 1 : 0)

        case .ensureAssets:
            let t0 = DispatchTime.now()
            guard SpeechTranscriber.isAvailable else {
                writeErrorLine("Apple SpeechTranscriber is unavailable on this Mac", ms: elapsedMs(since: t0))
                exit(1)
            }
            guard let locale = await cache.resolve(parsed.locale) else {
                writeErrorLine("Unsupported Apple SpeechTranscriber locale: \(parsed.locale)", ms: elapsedMs(since: t0))
                exit(1)
            }
            do {
                let status = try await cache.ensureAssets(for: locale)
                writeJSONLine(ProbeResponse(
                    ok: true,
                    available: true,
                    locale: locale.identifier,
                    installed: status == .installed,
                    status: statusString(status),
                    error: nil
                ))
                exit(0)
            } catch {
                writeErrorLine("Asset installation failed for '\(locale.identifier)': \(error.localizedDescription)", ms: elapsedMs(since: t0))
                exit(1)
            }

        case .transcribe(let wavPath):
            let t0 = DispatchTime.now()
            guard SpeechTranscriber.isAvailable else {
                writeErrorLine("Apple SpeechTranscriber is unavailable on this Mac", ms: elapsedMs(since: t0))
                exit(1)
            }
            guard let locale = await cache.resolve(parsed.locale) else {
                writeErrorLine("Unsupported Apple SpeechTranscriber locale: \(parsed.locale)", ms: elapsedMs(since: t0))
                exit(1)
            }
            do {
                _ = try await cache.ensureAssets(for: locale)
                let text = try await transcribeFile(wavPath: wavPath, locale: locale, vocab: parsed.vocab)
                writeJSONLine(TranscribeResponse(
                    ok: true,
                    text: text,
                    locale: locale.identifier,
                    ms: elapsedMs(since: t0),
                    error: nil
                ))
                exit(0)
            } catch {
                writeErrorLine(error.localizedDescription, ms: elapsedMs(since: t0))
                exit(1)
            }

        case .serve:
            let t0 = DispatchTime.now()
            guard SpeechTranscriber.isAvailable else {
                writeErrorLine("Apple SpeechTranscriber is unavailable on this Mac", ms: elapsedMs(since: t0))
                exit(1)
            }
            guard let defaultLocale = await cache.resolve(parsed.locale) else {
                writeErrorLine("Unsupported Apple SpeechTranscriber locale: \(parsed.locale)", ms: elapsedMs(since: t0))
                exit(1)
            }
            do {
                _ = try await cache.ensureAssets(for: defaultLocale)
                try await warmUp(locale: defaultLocale)
            } catch {
                writeErrorLine("Failed to initialize Apple SpeechAnalyzer: \(error.localizedDescription)", ms: elapsedMs(since: t0))
                exit(1)
            }

            writeJSONLine(ReadyResponse(
                ok: true,
                ready: true,
                locale: defaultLocale.identifier,
                ms: elapsedMs(since: t0)
            ))

            var currentDefault = defaultLocale
            let decoder = JSONDecoder()
            for await line in stdinLineStream() {
                let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
                if trimmed.isEmpty { continue }

                let reqStart = DispatchTime.now()
                guard let data = trimmed.data(using: .utf8),
                      let req = try? decoder.decode(Request.self, from: data)
                else {
                    writeErrorLine("invalid JSON request", ms: elapsedMs(since: reqStart))
                    continue
                }

                if req.cmd == "quit" {
                    break
                }

                guard let wavPath = req.wav, !wavPath.isEmpty else {
                    writeErrorLine("missing 'wav' path in request", ms: elapsedMs(since: reqStart))
                    continue
                }

                let targetLocale: Locale
                if let reqLoc = req.locale, !reqLoc.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    guard let resolved = await cache.resolve(reqLoc) else {
                        writeErrorLine("unsupported locale '\(reqLoc)'", ms: elapsedMs(since: reqStart))
                        continue
                    }
                    targetLocale = resolved
                    currentDefault = resolved
                } else {
                    targetLocale = currentDefault
                }

                do {
                    _ = try await cache.ensureAssets(for: targetLocale)
                    let text = try await transcribeFile(
                        wavPath: wavPath,
                        locale: targetLocale,
                        vocab: req.vocab?.terms ?? []
                    )
                    writeJSONLine(TranscribeResponse(
                        ok: true,
                        text: text,
                        locale: targetLocale.identifier,
                        ms: elapsedMs(since: reqStart),
                        error: nil
                    ))
                } catch {
                    writeErrorLine(error.localizedDescription, ms: elapsedMs(since: reqStart))
                }
            }
        }
    }
}
