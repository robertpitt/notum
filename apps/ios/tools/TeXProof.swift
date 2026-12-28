// Standalone simulator target. The production binary has no test hooks.
import UIKit

@main
final class ProofApp: UIResponder, UIApplicationDelegate {
    var window: UIWindow?

    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        let window = UIWindow(frame: UIScreen.main.bounds)
        window.rootViewController = UIViewController()
        window.makeKeyAndVisible()
        self.window = window
        Task { @MainActor in
            let folder = URL.documentsDirectory
            let input = folder.appending(component: "input")
            var results = [String: String]()
            do {
                let files = try FileManager.default.contentsOfDirectory(at: input, includingPropertiesForKeys: nil)
                let kit = input.appending(component: "test.notum-tex")
                for file in files.sorted(by: { $0.path < $1.path }) where file.pathExtension == "zip" {
                    let name = file.deletingPathExtension().lastPathComponent
                    do {
                        let session = try OfflineTeX()
                        let proof = try await session.proof(zip: file, kit: kit)
                        try Data(session.report.utf8).write(to: folder.appending(component: name + ".json"),
                                                           options: .withoutOverwriting)
                        try proof.write(to: folder.appending(component: name + ".pdf"), options: .withoutOverwriting)
                        results[name] = "OK"
                    } catch {
                        results[name] = error.localizedDescription
                    }
                    try JSONEncoder().encode(results).write(to: folder.appending(component: "progress.json"), options: .atomic)
                }
            } catch { results["error"] = error.localizedDescription }
            try JSONEncoder().encode(results).write(to: folder.appending(component: "results.json"), options: .atomic)
        }
        return true
    }
}
