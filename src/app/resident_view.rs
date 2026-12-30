//! 常駐（v5.2.0 R-12）の設定を反映し、状態を設定画面に出す。
//!
//! 常駐するプロセスの中身は `crate::resident`

use iced::Task;

use super::aids::Aid;
use super::App;
use crate::render::Message;
use crate::resident::{MEMO_FAILED, RUNNING, SHOW_FAILED};

impl App {
    /// 設定に合わせて常駐を起こす・止める・読み直させる。**試験では動かさない**（利用者の常駐とレジストリに触るため）
    pub(super) fn sync_resident(&self) -> Task<Message> {
        if cfg!(not(windows)) || cfg!(test) || self.automation {
            return Task::none();
        }
        let resident = self.settings.aid.resident;
        let at_sign_in = self.settings.aid.resident_at_sign_in;
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        // 起こして答えを待つことがあるので、画面のスレッドでは行わない
        std::thread::spawn(move || {
            #[cfg(windows)]
            let status = crate::resident::sync(resident, at_sign_in);
            #[cfg(not(windows))]
            let status = {
                let _ = (resident, at_sign_in);
                Ok(0)
            };
            let _ = sender.send(status);
        });
        Task::perform(async move { receiver.await.unwrap_or(Ok(0)) }, |status| {
            Message::Aid(Aid::Resident(status))
        })
    }

    /// 設定画面に出す、常駐の状態と説明
    pub(super) fn resident_notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        match &self.aids.resident {
            Some(Ok(flags)) => {
                let on = flags & RUNNING != 0;
                notes.push(
                    if on {
                        "常駐しています。"
                    } else {
                        "常駐していません。"
                    }
                    .to_owned(),
                );
                for (bit, name) in [
                    (MEMO_FAILED, "クイックメモを開く"),
                    (SHOW_FAILED, "ウィンドウを前面に表示する"),
                ] {
                    if flags & bit != 0 {
                        notes.push(format!(
                            "{name}ホットキーを登録できません。ほかのアプリが使っているか、書き方が正しくありません。"
                        ));
                    }
                }
            }
            Some(Err(error)) => notes.push(error.clone()),
            None => {}
        }
        notes.push(
            "ホットキーは、Ctrl・Alt・Win のどれかと、英数字・F1〜F24・Space などを + でつないで入力します。空なら使いません。"
                .to_owned(),
        );
        notes.push(
            "「常駐を終了」で止めた常駐は、次にアプリを起動したときにまた始まります。".to_owned(),
        );
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 登録できなかったホットキーだけを知らせる
    #[test]
    fn failed_hotkeys_are_reported() {
        let mut app = App::new().0;
        app.aids.resident = Some(Ok(RUNNING | SHOW_FAILED));
        let notes = app.resident_notes().join("\n");
        assert!(notes.contains("常駐しています"));
        assert!(notes.contains("前面に表示するホットキーを登録できません"));
        assert!(!notes.contains("クイックメモを開くホットキーを登録できません"));
    }
}
