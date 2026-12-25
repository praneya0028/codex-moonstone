// Turns speech into text on this Mac. Nothing leaves it and nothing is saved.
//
// Reads "start 1" and "stop" lines. Writes one JSON object per line, each with the number of its recording as "turn":
//   {"type":"level","level":0.4}   how loud it is
//   {"type":"live","text":"..."}   everything heard so far
//   {"type":"done","text":"..."}   the final words
//   {"type":"error","text":"..."}
//
// Apple has two engines. One reports a word every quarter of a second, the other only about once a second but it is more accurate.
// Both listen at the same time: the quick one is shown while you talk, the accurate one writes the final words.

import AVFoundation
import Foundation
import Speech

func write(_ message: [String: Any]) {
  guard let data = try? JSONSerialization.data(withJSONObject: message) else { return }
  FileHandle.standardOutput.write(data + Data([10]))
}

struct Engines {
  let accurate: SpeechTranscriber
  let quick: DictationTranscriber?

  init() async {
    let spoken = await SpeechTranscriber.supportedLocale(equivalentTo: Locale.current) ?? Locale(identifier: "en_US")
    accurate = SpeechTranscriber(
      locale: spoken, transcriptionOptions: [], reportingOptions: [.volatileResults, .fastResults], attributeOptions: [])
    if let locale = await DictationTranscriber.supportedLocale(equivalentTo: spoken) {
      let engine = DictationTranscriber(
        locale: locale, contentHints: [.shortForm], transcriptionOptions: [.punctuation],
        reportingOptions: [.volatileResults, .frequentFinalization], attributeOptions: [])
      quick = await AssetInventory.status(forModules: [engine]) == .unsupported ? nil : engine
    } else {
      quick = nil
    }
  }

  var modules: [any SpeechModule] { quick.map { [accurate, $0] } ?? [accurate] }
}

// Looked up once when the helper starts, so the microphone can open without waiting for it.
let audioFormat = Task { await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: Engines().modules) }

/// Finished words plus a last part the engine may still change.
struct Heard {
  var words = ""
  var open = ""

  mutating func take(_ text: AttributedString, isFinal: Bool) {
    let text = String(text.characters)
    if isFinal { words += text }
    open = isFinal ? "" : text
  }

  var all: String { words + open }
  var isEmpty: Bool { all.allSatisfy(\.isWhitespace) }
}

actor Transcript {
  private let say: ([String: Any]) -> Void
  private var accurate = Heard()
  private var quick = Heard()

  init(_ say: @escaping @Sendable ([String: Any]) -> Void) { self.say = say }

  func accurate(_ text: AttributedString, _ isFinal: Bool) {
    accurate.take(text, isFinal: isFinal)
    if quick.isEmpty { show(accurate) }
  }

  func quick(_ text: AttributedString, _ isFinal: Bool) {
    quick.take(text, isFinal: isFinal)
    show(quick)
  }

  private func show(_ heard: Heard) {
    if !heard.isEmpty { say(["type": "live", "text": heard.all]) }
  }

  var final: String { accurate.isEmpty ? quick.all : accurate.all }
}

final class Session: @unchecked Sendable {
  private let engine = AVAudioEngine()
  private let (audio, feed) = AsyncStream<AnalyzerInput>.makeStream()
  private let gate = NSLock()
  private let turn: Int
  private var stopped = false
  private var micOpen = false

  init(turn: Int) { self.turn = turn }

  private func say(_ message: [String: Any]) {
    write(message.merging(["turn": turn]) { $1 })
  }

  func start(file: String?) {
    Task {
      var words = ""
      do { words = try await self.run(file: file) } catch { say(["type": "error", "text": error.localizedDescription]) }
      self.stop()
      say(["type": "done", "text": words])
    }
  }

  func stop() {
    gate.withLock {
      stopped = true
      if micOpen {
        engine.stop()
        engine.inputNode.removeTap(onBus: 0)
        micOpen = false
      }
    }
    feed.finish()
  }

  private func run(file: String?) async throws -> String {
    guard let format = await audioFormat.value else {
      say(["type": "error", "text": "speech model is not installed"])
      return ""
    }
    // The microphone opens first. What it hears while the engines load waits in line, so the first word is never lost.
    if let file { playFile(file, as: format) } else { try await openMic(as: format) }
    let engines = await Engines()
    let transcript = Transcript { self.say($0) }
    let analyzer = SpeechAnalyzer(modules: engines.modules)
    let listening = Task {
      try await withThrowingTaskGroup(of: Void.self) { group in
        group.addTask {
          for try await result in engines.accurate.results { await transcript.accurate(result.text, result.isFinal) }
        }
        if let quick = engines.quick {
          group.addTask {
            for try await result in quick.results { await transcript.quick(result.text, result.isFinal) }
          }
        }
        try await group.waitForAll()
      }
    }
    guard let last = try await analyzer.analyzeSequence(audio) else {
      listening.cancel()
      await analyzer.cancelAndFinishNow()
      return ""
    }
    try await analyzer.finalizeAndFinish(through: last)
    try await listening.value
    return await transcript.final
  }

  private func openMic(as format: AVAudioFormat) async throws {
    guard await AVCaptureDevice.requestAccess(for: .audio) else {
      return say(["type": "error", "text": "microphone access is off for this terminal"])
    }
    // Held for the whole open, so a quick release can never leave the microphone on.
    try gate.withLock {
      if stopped { return }
      let source = engine.inputNode.outputFormat(forBus: 0)
      guard let converter = AVAudioConverter(from: source, to: format) else { return }
      engine.inputNode.installTap(onBus: 0, bufferSize: 1024, format: source) { [weak self] buffer, _ in
        self?.push(buffer, converter, format)
      }
      micOpen = true
      try engine.start()
    }
  }

  private func push(_ buffer: AVAudioPCMBuffer, _ converter: AVAudioConverter, _ format: AVAudioFormat) {
    let frames = AVAudioFrameCount(Double(buffer.frameLength) * format.sampleRate / buffer.format.sampleRate) + 32
    guard let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames) else { return }
    var used = false
    converter.convert(to: out, error: nil) { _, status in
      status.pointee = used ? .noDataNow : .haveData
      used = true
      return buffer
    }
    guard out.frameLength > 0 else { return }
    feed.yield(AnalyzerInput(buffer: out))
    if let samples = buffer.floatChannelData?[0] {
      var sum: Float = 0
      for i in 0..<Int(buffer.frameLength) { sum += samples[i] * samples[i] }
      let loudness = (sum / Float(max(buffer.frameLength, 1))).squareRoot()
      say(["type": "level", "level": Double(min(1, loudness * 12))])
    }
  }

  // For tests: plays an audio file at real speed instead of opening the microphone.
  private func playFile(_ path: String, as format: AVAudioFormat) {
    guard let file = try? AVAudioFile(forReading: URL(fileURLWithPath: path)),
      let converter = AVAudioConverter(from: file.processingFormat, to: format)
    else { return say(["type": "error", "text": "cannot read \(path)"]) }
    Task {
      let step = AVAudioFrameCount(file.processingFormat.sampleRate / 20)
      while !stopped, let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: step),
        (try? file.read(into: buffer, frameCount: step)) != nil, buffer.frameLength > 0
      {
        push(buffer, converter, format)
        try? await Task.sleep(for: .milliseconds(50))
      }
    }
  }
}

@main struct Voice {
  static func main() async {
    let arguments = CommandLine.arguments
    let file = arguments.count > 2 && arguments[1] == "--file" ? arguments[2] : nil
    _ = audioFormat
    var session: Session?
    while let line = readLine() {
      if line.hasPrefix("start ") {
        session?.stop()
        session = Session(turn: Int(line.dropFirst(6)) ?? 0)
        session?.start(file: file)
      } else if line == "stop" {
        session?.stop()
        session = nil
      }
    }
    session?.stop()
  }
}
