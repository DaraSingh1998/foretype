import Carbon
import Foundation

/// The languages the user probably writes, for the model recommendation only: from settings
/// macOS already has, never from anything typed or read. Main thread (Text Input Sources).
enum WritingLanguages {
    /// BCP 47 tags: the preferred languages, then the language of each enabled keyboard or
    /// input method ("hi" for Devanagari, "hi-Latn" for Hindi Transliteration).
    static func current() -> [String] {
        merge(preferred: Locale.preferredLanguages, inputSources: enabledInputSources())
    }

    /// Only an input source's first language counts, the one it is meant for: the rest are
    /// every language its keys can type (about 200 for ABC – India, and Hindi among them for
    /// Unicode Hex Input).
    static func merge(preferred: [String], inputSources: [[String]]) -> [String] {
        var out: [String] = []
        for tag in preferred + inputSources.compactMap(\.first) where !tag.isEmpty && !out.contains(tag) { out.append(tag) }
        return out
    }

    private static func enabledInputSources() -> [[String]] {
        guard let list = TISCreateInputSourceList(nil, false)?.takeRetainedValue() as? [TISInputSource] else { return [] }
        return list.map { source in
            guard let raw = TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages) else { return [] }
            return Unmanaged<CFArray>.fromOpaque(raw).takeUnretainedValue() as? [String] ?? []
        }
    }
}
