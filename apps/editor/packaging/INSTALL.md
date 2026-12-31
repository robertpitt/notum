# Open Notum manuscripts from your desktop

Verify the download checksum and extract the entire archive into a permanent folder.
Keep the command-line tools, fonts, notices and desktop files together. You can run
the editor directly or use these steps to open `.notum` files from the file manager.

## macOS

Copy `Notum.app` to Applications and open it once. This copy includes its own
fonts and notices. The app is ad hoc signed for local integrity and has no
Developer ID signature or Apple notarisation. Follow your Mac’s security policy.

If another editor opens a manuscript, select a `.notum` file in Finder, choose
**Get Info → Open with → Notum** and click **Change All**. To uninstall, remove
the app from Applications. Keep the extracted app in place for `./notum editor`.

## Windows

In PowerShell, from the extracted folder, run `.\Register-Notum.ps1`. The script
registers this copy for your user account. If your organisation restricts scripts,
use **Open with → Choose another app** and browse to `notum-editor.exe`.

To set a default, right-click a `.notum` file, choose **Open with**, select Notum
and choose **Always**. Before deleting the package, run
`.\Register-Notum.ps1 -Unregister`. The standalone CLI download has no editor.

## Linux

On a freedesktop-compatible desktop, install `shared-mime-info` and
`desktop-file-utils`. Run `./install-desktop.sh` in the extracted directory.
This adds Notum to your applications menu and registers the manuscript type
and icons in your user data directory. If necessary, choose Notum from
**Open With** or run `xdg-mime default dev.notum.editor.desktop text/x-notum`.

Run `./install-desktop.sh --uninstall` before deleting this package.

## Use the optional Notum skill

Copy the entire `skills/notum` directory from this archive into your agent's
skills directory. For Codex, use `.agents/skills/notum` inside a project.
Keep the starter document in `assets/` and the interface settings in `agents/`.
Start a new session and ask the agent to use `$notum` to turn your notes into
an editable manuscript and a PDF. If the CLI is outside your PATH, give the
agent the path to the extracted executable.

## Check the installation

Double-click `documentation.notum` and check that the editor opens that file.
Use `examples/kitchen-sync.notum` to try a second document. After moving or
upgrading a Windows or Linux package, run the registration step from the new folder.
