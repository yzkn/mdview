//! AI パネルの見た目（v4.0.0 R-01〜R-10・v4.1.0 R-11〜R-15）。状態と操作は `ai.rs`

use iced::widget::{button, column, container, row, scrollable, text, text_editor, Space};
use iced::{Element, Length};

use super::ai::{AgentChoice, AiMessage, AiSetting, Auth, Entry, ToolState, INPUT_ID, LOG_ID};
use super::{fluent, App};
use crate::ai::claude::LoginKind;
use crate::ai::{custom, AgentKind, PermissionMode, Wire};
use crate::render::Message;

impl App {
    /// パネルの見た目
    pub(super) fn ai_panel_view(&self) -> Element<'_, Message> {
        let kind = self.ai_target();
        let header = row![
            text("AI パネル").size(14),
            Space::new().width(Length::Fill),
            small_button("質問先", AiMessage::ToggleStatus),
            small_button("履歴", AiMessage::ToggleHistory),
            small_button("新しい会話", AiMessage::NewChat),
            small_button("✕", AiMessage::Toggle),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let body: Element<'_, Message> =
            if !self.settings.ai_panel_enabled || !self.ai_consented(kind) {
                self.ai_consent_view(kind)
            } else if self.ai.status_open {
                self.ai_status_view()
            } else if self.ai.history_open {
                self.ai_history_view()
            } else {
                self.ai_chat_view(kind)
            };
        container(column![header, body].spacing(8))
            .padding(10)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(fluent::card)
            .into()
    }

    /// 質問先を選ぶ欄（v4.1.0 R-14）。答えの途中は選べない
    fn ai_target_pick(&self, kind: AgentKind) -> Element<'_, Message> {
        let choices = self.ai_choices();
        let selected = choices.iter().find(|c| c.kind == kind).cloned();
        let busy = self.ai.busy;
        fluent::pick_list(choices, selected, move |choice: AgentChoice| {
            if busy {
                Message::Noop
            } else {
                Message::Ai(AiMessage::Target(choice.kind))
            }
        })
        .text_size(11)
        .into()
    }

    /// モデルを選ぶ欄（v4.1.0 R-15）。ACP で選択肢がまだ分からなければ、覚えているモデルの名前だけ出す
    fn ai_model_pick(&self, kind: AgentKind) -> Element<'_, Message> {
        let choices = self.ai_model_choices(kind);
        if choices.is_empty() {
            let name = match (self.ai.session(kind), self.ai_model_remembered(kind)) {
                (Some(session), _) if session.model.is_some() => {
                    format!("モデル: {}", session.model.clone().unwrap_or_default())
                }
                (_, Some(model)) => format!("モデル: {model}（会話を始めると選べます）"),
                (Some(_), None) => "モデル: CLI の設定".into(),
                (None, None) => "モデル: 既定（会話を始めると選べます）".into(),
            };
            return text(name).size(11).into();
        }
        let selected = self.ai_model_selected(kind);
        let busy = self.ai.busy;
        fluent::pick_list(choices, selected, move |choice: super::ai::ModelChoice| {
            if busy {
                Message::Noop
            } else {
                Message::Ai(AiMessage::Model(choice.value))
            }
        })
        .text_size(11)
        .into()
    }

    /// 外部通信への同意（R-09。v4.1.0 から質問先ごと）
    fn ai_consent_view(&self, kind: AgentKind) -> Element<'_, Message> {
        let label = self.ai_label(kind);
        let mut body = column![text("外部への送信について").size(13)].spacing(8);
        if self.settings.ai_panel_enabled && self.ai_enabled_agents().len() > 1 {
            body = body.push(
                row![text("質問先").size(12), self.ai_target_pick(kind)]
                    .spacing(8)
                    .align_y(iced::Alignment::Center),
            );
        }
        let local = if self.ai_offline(kind) {
            "ローカルのモデルだけを使う設定でも、CLI の設定によってはネットワークを使うことがあります。"
        } else {
            ""
        };
        body = body
            .push(text(format!(
                "AI パネルは、お使いのコンピューターにインストールされている AI エージェントの CLI（{label}）を起動して対話します。使い始めると、次のものが CLI を通じてその提供元へ送信されます。{local}"
            ))
            .size(12))
            .push(text("・あなたの入力と、添えたもの（開いている文書の場所・選択範囲・ほかの AI との直近のやりとり）").size(12))
            .push(text("・CLI のツールが読み取った、作業フォルダーのファイルの内容（ツールを使うときは確認します）").size(12))
            .push(text(format!("送信先は CLI の提供元で、{app} の作者ではありません。ログインは CLI がブラウザーで行い、{app} はパスワードやトークンを受け取りません。同意は質問先ごとに確認し、設定の「AI パネル」から取り消せます。", app = mdview_core::APP_NAME)).size(12))
            .push(
                row![
                    button(text("同意して使用").size(12))
                        .style(fluent::accent)
                        .padding([4, 12])
                        .on_press(Message::Ai(AiMessage::Consent)),
                    button(text("閉じる").size(12))
                        .style(fluent::standard)
                        .padding([4, 12])
                        .on_press(Message::Ai(AiMessage::Toggle)),
                ]
                .spacing(8),
            );
        scrollable(body).height(Length::Fill).into()
    }

    /// 質問先の状態（v4.1.0 R-13）。使う質問先ごとに、見つかったか・版・ログインの状態とボタン
    fn ai_status_view(&self) -> Element<'_, Message> {
        let mut list = column![
            text("質問先の状態").size(13),
            text("使う質問先は設定の「AI パネル」で選べます。").size(11),
        ]
        .spacing(8);
        for kind in self.ai_enabled_agents() {
            let state = self.ai.state(kind);
            let mut name = self.ai_choice_label(kind);
            if let Some(version) = &state.version {
                name.push(' ');
                name.push_str(version);
            }
            let mut line = row![text(name).size(12), Space::new().width(Length::Fill)]
                .spacing(6)
                .align_y(iced::Alignment::Center);
            if !self.ai_consented(kind) {
                line = line.push(text("未同意").size(11));
                line = line.push(small_button("同意する", AiMessage::Target(kind)));
                list = list.push(card(line.into()));
                continue;
            }
            line = self.ai_auth_controls(kind, &state.auth, line);
            if self.ai.session(kind).is_some() {
                line = line.push(text("（会話中）").size(11));
            }
            list = list.push(card(line.into()));
        }
        list = list.push(small_button("会話に戻る", AiMessage::ToggleStatus));
        scrollable(list).height(Length::Fill).into()
    }

    /// ログインの状態とボタン（状態の欄と、会話の上の 1 行で使う）
    fn ai_auth_controls<'a>(
        &'a self,
        kind: AgentKind,
        auth: &Auth,
        mut line: iced::widget::Row<'a, Message>,
    ) -> iced::widget::Row<'a, Message> {
        match auth {
            Auth::NotFound => {
                line = line.push(text("見つかりません").size(11));
                if let Some(url) = kind.install_url() {
                    line = line.push(small_button("インストール手順", AiMessage::OpenUrl(url)));
                }
            }
            Auth::Checking => line = line.push(text("確認しています…").size(11)),
            Auth::LoggingIn => {
                line = line.push(text("ブラウザでログイン中…").size(11));
                if kind.has_login_command() {
                    line = line.push(small_button("キャンセル", AiMessage::CancelLogin));
                }
            }
            Auth::In(what) => {
                line = line.push(text(format!("ログイン済み（{what}）")).size(11));
                line = line.push(small_button("ログアウト", AiMessage::Logout(kind)));
            }
            Auth::Out | Auth::Unknown => {
                if *auth == Auth::Out {
                    line = line.push(text("未ログイン").size(11));
                }
                if kind == AgentKind::ClaudeCode {
                    line = line.push(
                        fluent::pick_list(LoginKind::ALL.to_vec(), Some(self.ai.login_kind), |k| {
                            Message::Ai(AiMessage::LoginKind(k))
                        })
                        .text_size(11),
                    );
                }
                line = line.push(small_button("ログイン", AiMessage::Login(kind)));
                if kind == AgentKind::Copilot {
                    line = line.push(small_button("ログアウト", AiMessage::Logout(kind)));
                }
            }
        }
        line
    }

    fn ai_history_view(&self) -> Element<'_, Message> {
        let mut list = column![text("以前の会話（選択すると再開します）").size(12)].spacing(4);
        if self.ai.history.is_empty() {
            list = list.push(text("まだありません").size(12));
        }
        list = list.push(
            text("再開できるのは Claude Code の会話だけです。ほかの質問先は、新しい会話として始めます").size(11),
        );
        for item in &self.ai.history {
            let agents: Vec<String> = item
                .session_map()
                .keys()
                .filter_map(|key| AgentKind::from_key(key))
                .map(|kind| self.ai_label(kind))
                .collect();
            let resumable = item
                .session_map()
                .keys()
                .filter_map(|key| AgentKind::from_key(key))
                .any(|kind| kind.wire() == Wire::Claude);
            let entry = button(
                column![
                    text(item.title.clone()).size(12),
                    text(format!("{}　{}", item.at, agents.join("・"))).size(10)
                ]
                .spacing(2),
            )
            .width(Length::Fill)
            .style(fluent::standard)
            .on_press_maybe(resumable.then(|| Message::Ai(AiMessage::Resume(item.id.clone()))));
            list = list.push(entry);
        }
        scrollable(list).height(Length::Fill).into()
    }

    fn ai_status_line(&self, kind: AgentKind) -> Element<'_, Message> {
        let state = self.ai.state(kind);
        let mut name = self.ai_label(kind);
        if let Some(version) = &state.version {
            name.push(' ');
            name.push_str(version);
        }
        if self.ai_offline(kind) {
            name.push_str("（ローカル）");
        }
        let line = row![text(name).size(11), Space::new().width(Length::Fill)]
            .spacing(6)
            .align_y(iced::Alignment::Center);
        self.ai_auth_controls(kind, &state.auth, line).into()
    }

    fn ai_chat_view(&self, kind: AgentKind) -> Element<'_, Message> {
        let mut log = column![].spacing(8).padding([0, 4]);
        if self.ai.entries.is_empty() {
            log = log.push(
                text("開いている文書について質問したり、修正を依頼したりできます。エディタで選択した範囲を右クリックし、「選択範囲を AI パネルで質問」を選ぶと、その部分を添付できます。")
                    .size(12),
            );
        }
        for entry in &self.ai.entries {
            log = log.push(entry_view(entry));
        }
        let log = scrollable(log)
            .id(LOG_ID)
            // スクロールバーを文字に重ねない（右端の字が隠れる）
            .spacing(6)
            .height(Length::Fill)
            .width(Length::Fill);

        let mut bottom = column![].spacing(6);
        // ACP の認証の方法（v4.1.0 R-13）
        if let Some((_, methods)) = &self.ai.auth_methods {
            let mut options = row![].spacing(6);
            for method in methods {
                options = options.push(
                    button(text(method.name.clone()).size(12))
                        .padding([3, 10])
                        .style(fluent::accent)
                        .on_press(Message::Ai(AiMessage::Authenticate(method.id.clone()))),
                );
            }
            bottom = bottom.push(card(
                column![text("ログインの方法を選んでください").size(12), options]
                    .spacing(6)
                    .into(),
            ));
        }
        // 許可の確認（R-07）
        if let Some(request) = self.ai.pending.front() {
            let mut options = row![].spacing(6);
            for option in &request.options {
                options = options.push(
                    button(text(option.label.clone()).size(12))
                        .padding([3, 10])
                        .style(if option.allow {
                            fluent::accent
                        } else {
                            fluent::standard
                        })
                        .on_press(Message::Ai(AiMessage::Permission(option.id.clone()))),
                );
            }
            bottom = bottom.push(card(
                column![
                    text(format!("許可しますか: {}", request.tool)).size(12),
                    text(request.summary.clone()).size(11),
                    options,
                ]
                .spacing(6)
                .into(),
            ));
        }
        // 質問先とモデル（v4.1.0 R-14・R-15）
        bottom = bottom.push(
            row![
                text("質問先").size(11),
                self.ai_target_pick(kind),
                self.ai_model_pick(kind)
            ]
            .spacing(6)
            .align_y(iced::Alignment::Center),
        );
        // 添えるもの（R-05）
        let mut attach = row![iced::widget::checkbox(self.ai.attach_document)
            .label("文書の場所を添付")
            .text_size(11)
            .on_toggle(|on| Message::Ai(AiMessage::AttachDocument(on)))]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        if let Some(selection) = &self.ai.selection {
            attach = attach.push(
                text(format!(
                    "選択範囲 {}〜{} 行目",
                    selection.start_line, selection.end_line
                ))
                .size(11),
            );
            attach = attach.push(small_button("解除", AiMessage::ClearSelection));
        }
        bottom = bottom.push(attach);
        let ctrl_enter = self.settings.ai_send_ctrl_enter;
        let input = text_editor(&self.ai.input)
            .id(INPUT_ID)
            .placeholder(if ctrl_enter {
                "Ctrl+Enter で送信"
            } else {
                "Enter で送信・Shift+Enter で改行"
            })
            .height(Length::Fixed(90.0))
            .size(13)
            .on_action(|action| Message::Ai(AiMessage::Input(action)))
            .key_binding(move |press| {
                use iced::keyboard::key::Named;
                use iced::keyboard::Key;
                if press.key == Key::Named(Named::Enter)
                    && matches!(press.status, text_editor::Status::Focused { .. })
                {
                    let send = if ctrl_enter {
                        press.modifiers.command()
                    } else {
                        !press.modifiers.shift() && !press.modifiers.command()
                    };
                    if send {
                        return Some(text_editor::Binding::Custom(Message::Ai(AiMessage::Send)));
                    }
                }
                text_editor::Binding::from_key_press(press)
            });
        bottom = bottom.push(input);
        let mut actions = row![].spacing(6).align_y(iced::Alignment::Center);
        if self.ai.crashed.is_some() {
            actions = actions.push(small_button("再起動", AiMessage::Restart));
        }
        actions = actions.push(Space::new().width(Length::Fill));
        if self.ai.busy {
            actions = actions.push(text("応答中…").size(11));
            actions = actions.push(small_button("停止", AiMessage::Stop));
        } else {
            actions = actions.push(
                button(text("送信").size(12))
                    .padding([3, 14])
                    .style(fluent::accent)
                    .on_press_maybe(
                        (self.ai.state(kind).auth != Auth::NotFound)
                            .then_some(Message::Ai(AiMessage::Send)),
                    ),
            );
        }
        bottom = bottom.push(actions);
        column![self.ai_status_line(kind), log, bottom]
            .spacing(8)
            .height(Length::Fill)
            .into()
    }
}

impl App {
    /// 設定画面の「AI パネル」（v4.0.0 R-08・v4.1.0）
    pub(super) fn ai_page(&self) -> Element<'_, Message> {
        use super::settings_view::{heading, line, note, toggle, with_reset, SettingChange};
        let s = &self.settings;
        let d = crate::io::settings::Settings::default();
        let mode = self.ai_mode();
        let default = self.ai_default_agent();
        let choices = self.ai_choices();
        let selected = choices.iter().find(|c| c.kind == default).cloned();
        let mut page = column![
            heading("AI パネル"),
            with_reset(
                toggle(
                    "AI パネルを使う（オンにすると、外部への送信について確認します）",
                    s.ai_panel_enabled,
                    SettingChange::AiEnabled
                ),
                s.ai_panel_enabled.then_some(SettingChange::AiEnabled(false)),
            ),
            note("お使いのコンピューターにインストールされている AI エージェントの CLI を、ウィンドウの右端のパネルから使います。表示メニューの「AI パネル」（Ctrl+Shift+A）で表示します。モバイル版にはありません。"),
            with_reset(
                line(
                    "既定の質問先",
                    fluent::pick_list(choices, selected, |choice: AgentChoice| {
                        Message::Setting(SettingChange::AiAgent(choice.kind))
                    })
                    .text_size(12),
                ),
                (s.ai_agent != d.ai_agent).then(|| SettingChange::AiAgent(AgentKind::default())),
            ),
            heading("使う質問先"),
            note("チェックした質問先を、AI パネルの入力欄の上で切り替えられます。初めて使う質問先は、送信の前に外部への送信について確認します。実行ファイルの場所が空なら、PATH から検索します。"),
        ]
        .spacing(8);
        let enabled = self.ai_enabled_agents();
        for kind in AgentKind::BUILTIN {
            page = page.push(self.ai_agent_row(kind, enabled.contains(&kind)));
        }
        page = page
            .push(
                row![
                    container(text("Claude Code のモデル（空なら既定）").size(12))
                        .width(Length::Fixed(200.0)),
                    fluent::field(
                        "fable・opus・sonnet・haiku か正式名",
                        crate::io::settings::ai_map_get(&s.ai_models, AgentKind::ClaudeCode.key())
                            .unwrap_or("")
                    )
                    .on_input(|v| Message::Setting(SettingChange::Ai(AiSetting::Model(
                        AgentKind::ClaudeCode,
                        v
                    ))))
                    .size(12)
                    .width(Length::Fixed(280.0)),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center),
            )
            .push(
                row![
                    container(text("GitHub Copilot CLI のモデル（空なら既定）").size(12))
                        .width(Length::Fixed(200.0)),
                    fluent::field(
                        "auto か正式名（例: claude-haiku-4.5）",
                        crate::io::settings::ai_map_get(&s.ai_models, AgentKind::Copilot.key())
                            .unwrap_or("")
                    )
                    .on_input(|v| Message::Setting(SettingChange::Ai(AiSetting::Model(
                        AgentKind::Copilot,
                        v
                    ))))
                    .size(12)
                    .width(Length::Fixed(280.0)),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center),
            )
            .push(note("GitHub Copilot CLI のモデルの正式名は、copilot help config で確認できます。ほかの質問先のモデルは、AI パネルで会話を始めると選べます。選んだモデルは質問先ごとに記憶します。"))
            .push(with_reset(
                fluent::checkbox(s.ai_copilot_offline)
                    .label("GitHub Copilot CLI でローカルのモデルだけを使う")
                    .text_size(12)
                    .on_toggle(|on| Message::Setting(SettingChange::Ai(AiSetting::CopilotOffline(on)))),
                s.ai_copilot_offline
                    .then_some(SettingChange::Ai(AiSetting::CopilotOffline(false))),
            ))
            .push(note("Ollama などのローカルの LLM を、GitHub Copilot CLI を通して使います。ローカルのモデルの設定は CLI で行います（copilot help providers-local）。"))
            .push(with_reset(
                fluent::checkbox(s.ai_share_recent)
                    .label("質問先を切り替えたときに、直近のやりとりを添える")
                    .text_size(12)
                    .on_toggle(|on| Message::Setting(SettingChange::Ai(AiSetting::ShareRecent(on)))),
                (s.ai_share_recent != d.ai_share_recent)
                    .then_some(SettingChange::Ai(AiSetting::ShareRecent(d.ai_share_recent))),
            ))
            .push(note(SHARE_NOTE))
            .push(heading("登録した ACP の CLI"))
            .push(note("ACP（Agent Client Protocol）に対応した CLI を、10 件まで登録できます。引数には、ツールを使う前の確認を省くオプションを指定しないでください。"));
        for agent in &self.ai.custom {
            let kind = AgentKind::Custom(agent.slot);
            let slot = agent.slot;
            page = page.push(
                column![
                    row![
                        fluent::checkbox(enabled.contains(&kind))
                            .label(format!("登録した CLI {slot}"))
                            .text_size(12)
                            .on_toggle(move |on| Message::Setting(SettingChange::Ai(
                                AiSetting::Use(kind, on)
                            ))),
                        Space::new().width(Length::Fill),
                        button(text("削除").size(11))
                            .padding([2, 10])
                            .style(fluent::standard)
                            .on_press(Message::Setting(SettingChange::Ai(
                                AiSetting::CustomRemove(slot)
                            ))),
                    ]
                    .spacing(8)
                    .align_y(iced::Alignment::Center),
                    custom_field("表示名", "例: Kiro CLI", &agent.name, move |v| {
                        AiSetting::CustomName(slot, v)
                    }),
                    custom_field(
                        "実行ファイル",
                        "例: kiro-cli",
                        &agent.program,
                        move |v| { AiSetting::CustomProgram(slot, v) }
                    ),
                    custom_field("引数", "例: acp", &agent.args, move |v| {
                        AiSetting::CustomArgs(slot, v)
                    }),
                ]
                .spacing(4),
            );
        }
        page = page.push(
            button(text("CLI を登録").size(11))
                .padding([2, 10])
                .style(fluent::standard)
                .on_press_maybe(
                    (self.ai.custom.len() < custom::MAX)
                        .then_some(Message::Setting(SettingChange::Ai(AiSetting::CustomAdd))),
                ),
        );
        page = page.push(heading("会話"));
        page = page
            .push(with_reset(
                line(
                    "ツールを使う前の確認",
                    fluent::pick_list(PermissionMode::ALL.to_vec(), Some(mode), |mode| {
                        Message::Setting(SettingChange::AiPermissionMode(mode))
                    })
                    .text_size(12),
                ),
                (mode != PermissionMode::default())
                    .then(|| SettingChange::AiPermissionMode(PermissionMode::default())),
            ))
            .push(note(
                "確認なしですべてを実行するモードは選べません。変更は次の会話から反映されます。",
            ))
            .push(with_reset(
                line(
                    "作業フォルダー（空なら文書のフォルダー）",
                    fluent::field("", &s.ai_working_dir)
                        .on_input(|v| Message::Setting(SettingChange::AiWorkingDir(v)))
                        .size(12)
                        .width(Length::Fixed(280.0)),
                ),
                (!s.ai_working_dir.is_empty()).then(|| SettingChange::AiWorkingDir(String::new())),
            ))
            .push(with_reset(
                toggle(
                    "Ctrl+Enter で送信する（オフにすると Enter で送信し、Shift+Enter で改行）",
                    s.ai_send_ctrl_enter,
                    SettingChange::AiSendCtrlEnter,
                ),
                (s.ai_send_ctrl_enter != d.ai_send_ctrl_enter)
                    .then_some(SettingChange::AiSendCtrlEnter(d.ai_send_ctrl_enter)),
            ))
            .push(heading("外部への送信の同意"));
        let consents: Vec<(AgentKind, String)> = s
            .ai_consents
            .split('|')
            .filter_map(|pair| pair.split_once('='))
            .filter_map(|(key, at)| Some((AgentKind::from_key(key)?, at.to_owned())))
            .collect();
        if consents.is_empty() {
            page = page.push(note("まだ同意していません。"));
        }
        for (kind, at) in consents {
            page = page.push(
                row![
                    text(format!("{}: {at} に同意しました", self.ai_label(kind))).size(12),
                    button(text("取り消す").size(11))
                        .padding([2, 10])
                        .style(fluent::standard)
                        .on_press(Message::Setting(SettingChange::Ai(
                            AiSetting::RevokeConsent(kind)
                        ))),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center),
            );
        }
        if !s.ai_consents.is_empty() {
            page = page.push(
                button(text("同意をすべて取り消す").size(11))
                    .padding([2, 10])
                    .style(fluent::standard)
                    .on_press(Message::Setting(SettingChange::AiRevokeConsent)),
            );
        }
        page = page.push(text(format!("入力と添付したもの（文書の場所・選択範囲・ほかの AI との直近のやりとり）、CLI のツールが読み取ったファイルの内容は、CLI を通じてその提供元へ送信されます。ログインは CLI がブラウザーで行い、{} はパスワードやトークンを受け取りません。", mdview_core::APP_NAME)).size(11));
        page.into()
    }

    /// 決まった質問先の 1 行（使うか・実行ファイルの場所）
    fn ai_agent_row(&self, kind: AgentKind, on: bool) -> Element<'_, Message> {
        use super::settings_view::SettingChange;
        let path = self.ai_agent_path(kind);
        row![
            container(
                fluent::checkbox(on)
                    .label(self.ai_choice_label(kind))
                    .text_size(12)
                    .on_toggle(move |on| Message::Setting(SettingChange::Ai(AiSetting::Use(
                        kind, on
                    ))))
            )
            .width(Length::Fixed(240.0)),
            fluent::field(kind.program(), path)
                .on_input(move |v| Message::Setting(SettingChange::Ai(AiSetting::Path(kind, v))))
                .size(12)
                .width(Length::Fixed(240.0)),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .into()
    }
}

/// 直近のやりとりの設定の説明（数は `crate::ai::SHARE_TURNS`・`SHARE_CHARS` と同じ。試験で確かめる）
const SHARE_NOTE: &str = "添えるのは、切り替えた先の質問先がまだ見ていないやりとりのうち、直近の 3 往復（4,000 字まで）です。添えたものも送信されます。";

fn custom_field<'a>(
    label: &'a str,
    placeholder: &'a str,
    value: &'a str,
    change: impl Fn(String) -> AiSetting + 'a,
) -> Element<'a, Message> {
    use super::settings_view::SettingChange;
    row![
        container(text(label).size(12)).width(Length::Fixed(120.0)),
        fluent::field(placeholder, value)
            .on_input(move |v| Message::Setting(SettingChange::Ai(change(v))))
            .size(12)
            .width(Length::Fixed(320.0)),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center)
    .into()
}

fn card(content: Element<'_, Message>) -> Element<'_, Message> {
    container(content)
        .padding(8)
        .width(Length::Fill)
        .style(fluent::card)
        .into()
}

fn small_button(label: &str, message: AiMessage) -> Element<'_, Message> {
    button(text(label).size(11))
        .padding([2, 8])
        .style(fluent::standard)
        .on_press(Message::Ai(message))
        .into()
}

/// 答えを、地の文とコードブロックに分ける（コードブロックには「コピー」「文書に挿入」を付ける）
pub fn split_code_blocks(text: &str) -> Vec<(bool, String)> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut fence: Option<String> = None;
    for line in text.split('\n') {
        let trimmed = line.trim_start();
        match &fence {
            None if trimmed.starts_with("```") || trimmed.starts_with("~~~") => {
                let marker: String = trimmed
                    .chars()
                    .take_while(|c| *c == '`' || *c == '~')
                    .collect();
                if !current.trim().is_empty() {
                    parts.push((false, current.trim_end().to_owned()));
                }
                current.clear();
                fence = Some(marker);
            }
            Some(marker)
                if trimmed.starts_with(marker.as_str()) && trimmed.trim() == marker.as_str() =>
            {
                parts.push((true, current.trim_end_matches('\n').to_owned()));
                current.clear();
                fence = None;
            }
            _ => {
                current.push_str(line);
                current.push('\n');
            }
        }
    }
    if !current.trim().is_empty() {
        // 閉じていないコードブロック（届いている途中）もコードとして出す
        parts.push((fence.is_some(), current.trim_end().to_owned()));
    }
    parts
}

fn entry_view(entry: &Entry) -> Element<'_, Message> {
    match entry {
        Entry::User(input) => container(text(input.clone()).size(13))
            .padding(8)
            .width(Length::Fill)
            .style(fluent::card)
            .into(),
        // 太字にしない。UI の字体に太字が無く、字ごとに別の字体へ置き換わって語の間が崩れるため
        Entry::Speaker(label) => text(label.clone())
            .size(12)
            .style(iced::widget::text::primary)
            .into(),
        Entry::Assistant {
            text: answer,
            streaming,
        } => {
            let mut parts = column![].spacing(6);
            for (code, part) in split_code_blocks(answer) {
                if code {
                    parts = parts.push(
                        container(
                            column![
                                text(part.clone())
                                    .size(12)
                                    .font(crate::render::fonts::mono()),
                                row![
                                    small_button("コピー", AiMessage::Copy(part.clone())),
                                    small_button("文書に挿入", AiMessage::Insert(part)),
                                ]
                                .spacing(6),
                            ]
                            .spacing(4),
                        )
                        .padding(6)
                        .width(Length::Fill)
                        .style(container::rounded_box),
                    );
                } else {
                    parts = parts.push(text(part).size(13));
                }
            }
            if !*streaming && !answer.is_empty() {
                parts = parts.push(small_button(
                    "回答をコピー",
                    AiMessage::Copy(answer.clone()),
                ));
            }
            parts.into()
        }
        Entry::Tool {
            name,
            summary,
            state,
            ..
        } => {
            let mark = match state {
                ToolState::Running => "…",
                ToolState::Done => "✓",
                ToolState::Failed => "✗",
            };
            text(if summary.is_empty() {
                format!("{mark} {name}")
            } else {
                format!("{mark} {name}: {summary}")
            })
            .size(11)
            .into()
        }
        Entry::Notice(note) => text(note.clone()).size(11).into(),
        Entry::Error(error) => container(text(error.clone()).size(12))
            .padding(6)
            .width(Length::Fill)
            .style(container::danger)
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 説明の数は、添える上限と同じ
    #[test]
    fn share_note_matches_the_limits() {
        assert!(SHARE_NOTE.contains(&format!("直近の {} 往復", crate::ai::SHARE_TURNS)));
        assert_eq!(crate::ai::SHARE_CHARS, 4000);
        assert!(SHARE_NOTE.contains("4,000 字"));
    }

    #[test]
    fn code_blocks_are_split_out() {
        let parts = split_code_blocks("前\n```rust\nfn a() {}\n```\n後");
        assert_eq!(
            parts,
            [
                (false, "前".to_owned()),
                (true, "fn a() {}".to_owned()),
                (false, "後".to_owned())
            ]
        );
        // 届いている途中の、閉じていないブロック
        let parts = split_code_blocks("```\nabc");
        assert_eq!(parts, [(true, "abc".to_owned())]);
        // 長いフェンスの中の短いフェンスでは閉じない
        let parts = split_code_blocks("````md\n```\nx\n```\n````");
        assert_eq!(parts, [(true, "```\nx\n```".to_owned())]);
    }
}
