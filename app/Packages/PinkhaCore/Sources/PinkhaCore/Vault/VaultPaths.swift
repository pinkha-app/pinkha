import Foundation
import PinkhaFFI

/// Vault paths, as Rust speaks them: relative to the vault, `/`-separated,
/// no leading `/`; `""` is the vault itself (PHASE-2-VAULT-APP § 1.6).
public enum VaultPaths {

    /// The URL of `path` under `root`, or `nil` when `path` would leave the
    /// vault: an absolute path, a `..` component, or a symbolic link whose
    /// target lies outside `root`. Same refusal as Rust's
    /// `StdFileSystem::resolve`, plus the symbolic-link check that only the
    /// host can make.
    public static func resolve(_ path: String, under root: URL) -> URL? {
        var resolver = Resolver(root: root)
        return resolver.resolve(path)
    }

    /// `resolve` for a batch of paths under one root: the root and each
    /// folder are made canonical once, not once per file. `realpath(3)`
    /// stats every component of a path, and two of them per file were 690 ms
    /// of the 1.5 s it took to read 2,500 files on the simulator
    /// (PHASE-2-VAULT-APP § 7.3). Same answers as `resolve`, one by one.
    public struct Resolver {
        public let root: URL
        private let canonicalRoot: String
        private var canonicalFolders: [String: String] = [:]

        public init(root: URL) {
            self.root = root
            canonicalRoot = VaultPaths.canonical(root)
        }

        public mutating func resolve(_ path: String) -> URL? {
            guard !path.hasPrefix("/") else { return nil }
            let components = path.split(separator: "/", omittingEmptySubsequences: true)
            guard !components.contains("..") else { return nil }
            let meaningful = components.filter { $0 != "." }
            guard !meaningful.isEmpty else { return root }
            var url = root
            for component in meaningful {
                url.appendPathComponent(String(component))
            }
            let canonicalURL = canonical(of: url)
            guard canonicalURL == canonicalRoot || canonicalURL.hasPrefix(canonicalRoot + "/") else {
                return nil
            }
            return url
        }

        /// `realpath(folder)/name` equals `realpath(folder/name)` unless
        /// `name` is itself a symbolic link — then the whole path is asked.
        private mutating func canonical(of url: URL) -> String {
            var info = Darwin.stat()
            if lstat(url.path, &info) == 0, info.st_mode & S_IFMT == S_IFLNK {
                return VaultPaths.canonical(url)
            }
            let folder = url.deletingLastPathComponent()
            let base: String
            if let known = canonicalFolders[folder.path] {
                base = known
            } else {
                base = VaultPaths.canonical(folder)
                canonicalFolders[folder.path] = base
            }
            return base == "/" ? "/\(url.lastPathComponent)" : "\(base)/\(url.lastPathComponent)"
        }
    }

    /// The vault path of `url` — the inverse of `resolve` — with a
    /// placeholder's name turned into its real one (`.Note.md.icloud` →
    /// `Note.md`); `""` for the vault itself, `nil` outside it.
    public static func relative(_ url: URL, under root: URL) -> String? {
        let canonicalRoot = canonical(root)
        let canonicalURL = canonical(url)
        let relative: String
        if canonicalURL == canonicalRoot {
            relative = ""
        } else if canonicalURL.hasPrefix(canonicalRoot + "/") {
            relative = String(canonicalURL.dropFirst(canonicalRoot.count + 1))
        } else {
            return nil
        }
        let last = name(of: relative)
        guard let real = VaultPlaceholder.realName(ofPlaceholderNamed: last) else { return relative }
        return join(parent(of: relative), real)
    }

    /// `parent` + `name`, in vault form.
    public static func join(_ parent: String, _ name: String) -> String {
        parent.isEmpty ? name : "\(parent)/\(name)"
    }

    /// The vault path of the folder holding `path` (`""` for the vault's own items).
    public static func parent(of path: String) -> String {
        guard let slash = path.lastIndex(of: "/") else { return "" }
        return String(path[..<slash])
    }

    /// The last component of `path`.
    public static func name(of path: String) -> String {
        guard let slash = path.lastIndex(of: "/") else { return path }
        return String(path[path.index(after: slash)...])
    }

    /// `realpath(3)` of the deepest existing ancestor, then the rest as
    /// written. `resolvingSymlinksInPath()` is not used: it leaves a path
    /// that does not exist yet unresolved, so `/var/…/vault/new.md` would
    /// not start with the root's `/private/var/…/vault`.
    private static func canonical(_ url: URL) -> String {
        var existing = url.standardizedFileURL
        var rest: [String] = []
        while !FileManager.default.fileExists(atPath: existing.path), existing.path != "/" {
            rest.insert(existing.lastPathComponent, at: 0)
            existing.deleteLastPathComponent()
        }
        var base = existing.path
        if let resolved = realpath(existing.path, nil) {
            base = String(cString: resolved)
            free(resolved)
        }
        return rest.reduce(base) { $0 == "/" ? "/\($1)" : "\($0)/\($1)" }
    }
}

/// The legacy form of an iCloud file whose bytes are not on the device: a
/// hidden `.Note.md.icloud` property list beside where `Note.md` would be
/// (PHASE-2-VAULT-APP § 3.1). Rust never sees this name: the host reports
/// `Note.md` with `download = NotDownloaded`.
public enum VaultPlaceholder {

    private static let suffix = ".icloud"

    /// `Note.md` for `.Note.md.icloud`; `nil` for any other name.
    public static func realName(ofPlaceholderNamed name: String) -> String? {
        guard name.hasPrefix("."), name.hasSuffix(suffix) else { return nil }
        let inner = name.dropFirst().dropLast(suffix.count)
        return inner.isEmpty ? nil : String(inner)
    }

    /// `.Note.md.icloud` for `Note.md`.
    public static func placeholderName(for name: String) -> String {
        ".\(name)\(suffix)"
    }

    /// What a placeholder's property list says of the real file: its name
    /// (`NSURLNameKey`) and size (`NSURLFileSizeKey`). The name deduced from
    /// the placeholder's own name stands in when the list does not say, or
    /// names something that is not a single component.
    public static func describe(placeholderNamed name: String, plist: Data?) -> (name: String, size: UInt64?)? {
        guard let deduced = realName(ofPlaceholderNamed: name) else { return nil }
        guard let plist,
              let dictionary = try? PropertyListSerialization.propertyList(from: plist, format: nil) as? [String: Any]
        else { return (deduced, nil) }
        var realName = deduced
        if let named = dictionary["NSURLNameKey"] as? String,
           !named.isEmpty, !named.contains("/"), named != ".", named != ".." {
            realName = named
        }
        let size = (dictionary["NSURLFileSizeKey"] as? NSNumber)?.uint64Value
        return (realName, size)
    }
}

/// `ubiquitousItemDownloadingStatus` in the FFI's words.
public enum VaultDownloadState {

    public static func of(isUbiquitous: Bool?, status: URLUbiquitousItemDownloadingStatus?) -> VaultDownload {
        guard isUbiquitous == true else { return .notUbiquitous }
        switch status {
        case .some(.current): return .local
        case .some(.downloaded): return .stale
        case .some(.notDownloaded): return .notDownloaded
        default:
            // An iCloud item whose status is not given yet: its bytes are
            // here as far as anything says. Reading it is what tells.
            return .local
        }
    }
}
