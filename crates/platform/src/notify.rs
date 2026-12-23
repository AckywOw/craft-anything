//! A banner from the system when work ends while the person is in another program. Windows only
//! for now: elsewhere the taskbar or dock flash is all there is, and [`supported`] says so, so the
//! app can tell the person instead of offering a notification that never comes.

use crate::Process;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// Windows' own toast, shown by Windows PowerShell, which needs nothing installed. The words are
/// passed in the environment, never put into the script.
const SCRIPT: &str = "\
[void][Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]
$x=[Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$t=$x.GetElementsByTagName('text')
[void]$t.Item(0).AppendChild($x.CreateTextNode('Craft Anything'))
[void]$t.Item(1).AppendChild($x.CreateTextNode($env:CRAFT_NOTICE))
$app='{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($app).Show([Windows.UI.Notifications.ToastNotification]::new($x))";

/// Whether [`show`] can show anything on this system at all.
pub fn supported() -> bool {
    cfg!(windows)
}

/// Show `body` as a system notification, on a thread of its own. What came of it arrives on the
/// returned channel once: `Ok` when the system took it, or why not (for the log, not for people:
/// it can carry PowerShell's own words). Where notifications aren't [`supported`], the answer is
/// already there.
pub fn show(body: String) -> Receiver<Result<(), String>> {
    let (tx, rx) = channel();
    if !supported() {
        let _ = tx.send(Err("this system's notifications aren't supported".into()));
        return rx;
    }
    let failed = tx.clone();
    let shown = std::thread::Builder::new().name("notify".into()).spawn(move || {
        let run = Process::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
            .env("CRAFT_NOTICE", body)
            .timeout(Duration::from_secs(30))
            .stdout_cap(4096)
            .run_checked();
        let said = run.map(|_| ()).map_err(|e| e.to_string());
        if let Err(e) = &said {
            log::warn!("the notification couldn't be shown: {e}");
        }
        let _ = tx.send(said);
    });
    if let Err(e) = shown {
        log::warn!("the notification couldn't be shown: {e}");
        let _ = failed.send(Err(e.to_string()));
    }
    rx
}
