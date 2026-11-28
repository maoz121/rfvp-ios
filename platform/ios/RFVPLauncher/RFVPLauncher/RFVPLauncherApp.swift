import SwiftUI

@main
struct RFVPLauncherApp: App {
#if !SAKURA_STANDALONE
    @StateObject private var library = GameLibrary()

#endif

    var body: some Scene {
        WindowGroup {
#if SAKURA_STANDALONE
            SakuraGameView()
#else
            ContentView()
                .environmentObject(library)
#endif
        }
    }
}

#if SAKURA_STANDALONE
private struct SakuraGameView: View {
    @State private var finished = false
    private let root = Bundle.main.bundleURL.appendingPathComponent("Game", isDirectory: true)

    var body: some View {
        if !FileManager.default.fileExists(atPath: root.appendingPathComponent("Sakura.hcb").path) {
            Text("安装包缺少 Game/Sakura.hcb，请安装包含游戏资源的完整版本。")
                .padding()
        } else if finished {
            Button("重新进入游戏") { finished = false }
        } else {
            RFVPPlayerContainer(gameRoot: root.path, nls: "gbk", textHidpiEnabled: true) {
                DispatchQueue.main.async { finished = true }
            }
            .ignoresSafeArea()
            .statusBarHidden(true)
        }
    }
}
#endif
