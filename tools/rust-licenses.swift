// Collect the licenses shipped with Cargo's resolved dependencies, including vendored
// libraries such as libusb. Several crates ship the same text, so print each copy once.
import Foundation

struct Metadata: Decodable {
    struct Package: Decodable {
        let name, version, manifest_path: String
        let source: String?
    }
    let packages: [Package]
}

let metadata = try JSONDecoder().decode(Metadata.self, from: FileHandle.standardInput.readDataToEndOfFile())
var notices = [String: [String]]()
for package in metadata.packages where package.source != nil {
    let root = URL(fileURLWithPath: package.manifest_path).deletingLastPathComponent()
    for path in try FileManager.default.subpathsOfDirectory(atPath: root.path).sorted() {
        let file = root.appendingPathComponent(path)
        let name = file.lastPathComponent.uppercased()
        guard ["LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"].contains(where: name.hasPrefix),
              try file.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true else { continue }
        let text = try String(contentsOf: file, encoding: .utf8)
        notices[text, default: []].append("\(package.name) \(package.version) / \(path)")
    }
}
for (text, sources) in notices.sorted(by: { $0.value[0] < $1.value[0] }) {
    print(sources.joined(separator: "\n"))
    print(String(repeating: "=", count: 72))
    print(text, terminator: "\n\n")
}
