// SPDX-License-Identifier: GPL-3.0-or-later

//! Janela com o teclado reconhecido, a revisão dele e o que está limitado.

use std::cell::RefCell;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gf75_core::{Error, KnobMode, Revision, States, System};
use gtk::glib;

use crate::i18n::{describe, describe_mismatch, tr};
use crate::update;
use crate::worker::Status;

/// Onde está explicado como relatar uma revisão, em inglês e em português.
pub const REPORT: (&str, &str) = (
    "#report-an-untested-revision",
    "/blob/main/docs/protocolo.md#relatar-uma-revis%C3%A3o-nova",
);

/// Como voltar o teclado à configuração de fábrica, sem o app.
pub fn reset_hint() -> &'static str {
    tr(
        "If the keyboard misbehaves, hold Fn + Esc for 3 seconds. The keyboard resets itself, \
         without the app: its settings are lost, and macros and remapped keys may be erased.",
        "Se o teclado se comportar mal, segure Fn + Esc por 3 segundos. O próprio teclado se \
         restaura, sem o app: a configuração é perdida, e macros e teclas remapeadas podem ser \
         apagadas.",
    )
}

/// Textos da janela, separados dela para serem conferidos sem sessão gráfica.
#[derive(Debug, PartialEq, Eq)]
struct Summary {
    model: &'static str,
    connection: &'static str,
    revision: Option<String>,
    /// Só os conhecidos, e só com o teclado lido.
    system: Option<&'static str>,
    win: Option<&'static str>,
    knob: Option<&'static str>,
    notice: Option<Notice>,
    /// Motivo de não reconhecer o teclado ou a última falha, para o relato.
    technical: Option<String>,
    /// O atalho é do F75: não vale para um teclado de outro modelo.
    reset: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct Notice {
    title: &'static str,
    text: &'static str,
    /// Se vale relatar a revisão.
    report: bool,
}

impl Summary {
    fn new(
        status: &Status,
        revision: Option<&Revision>,
        states: States,
        failure: Option<&Error>,
    ) -> Self {
        let cable = tr("USB cable", "Cabo USB");
        let only_cable = tr(
            "Identified only over the USB cable",
            "Identificado só pelo cabo USB",
        );
        let (model, connection) = match status {
            Status::Disconnected => (
                tr("No keyboard found", "Nenhum teclado encontrado"),
                tr("Not connected", "Não conectado"),
            ),
            Status::Receiver => (only_cable, tr("2.4 GHz receiver", "Receptor 2.4 GHz")),
            Status::Bluetooth => (only_cable, "Bluetooth"),
            Status::Ready(_) => ("Epomaker x Aula F75", cable),
            Status::Unrecognized(_) => {
                (tr("Not a supported F75", "Não é um F75 compatível"), cable)
            }
            // A confirmação do modelo depende da resposta do teclado.
            _ => (tr("Not confirmed yet", "Ainda não confirmado"), cable),
        };
        if let Status::Unrecognized(mismatch) = status {
            return Self {
                model,
                connection,
                revision: revision.map(usb),
                system: None,
                win: None,
                knob: None,
                notice: Some(Notice {
                    title: tr("Keyboard Not Recognized", "Teclado não reconhecido"),
                    text: tr(
                        "GF75 changed nothing on it. The preview still works, but nothing can be applied.",
                        "O GF75 não alterou nada nele. A prévia funciona, mas nada pode ser aplicado.",
                    ),
                    report: false,
                }),
                technical: Some(format!(
                    "{}: {}",
                    tr("Not recognized", "Não reconhecido"),
                    describe_mismatch(mismatch)
                )),
                reset: false,
            };
        }
        let states = match status {
            Status::Ready(_) => states,
            _ => States::default(),
        };
        Self {
            model,
            connection,
            system: states.system.map(|system| match system {
                System::Windows => "Windows",
                System::Android => "Android",
                System::Mac => "Mac",
            }),
            win: states.win_locked.map(|locked| {
                if locked {
                    tr("Locked", "Travada")
                } else {
                    tr("Unlocked", "Livre")
                }
            }),
            knob: states.knob.map(|knob| match knob {
                KnobMode::Office => tr("Office, changes the volume", "Escritório, muda o volume"),
                KnobMode::Game => tr(
                    "Gaming, changes the brightness",
                    "Jogo, muda o brilho das teclas",
                ),
            }),
            revision: revision.map(|revision| {
                let tested = if revision.known {
                    tr("tested", "testada")
                } else {
                    tr("not tested", "não testada")
                };
                format!("{} ({tested})", usb(revision))
            }),
            notice: revision
                .filter(|revision| !revision.known)
                .map(|_| Notice {
                    title: tr("Revision Not Tested", "Revisão não testada"),
                    text: tr(
                        "Only the Static effect, brightness and on/off are available. The other effects and the audio reaction stay off until someone tests this revision.",
                        "Só o efeito Estático, brilho e liga/desliga estão disponíveis. Os outros efeitos e a reação ao áudio ficam desativados até que alguém teste esta revisão.",
                    ),
                    report: true,
                }),
            technical: failure.map(|error| {
                format!(
                    "{}: {}",
                    tr("Last failure", "Última falha"),
                    describe(error)
                )
            }),
            reset: true,
        }
    }
}

fn usb(revision: &Revision) -> String {
    revision
        .usb
        .clone()
        .unwrap_or_else(|| tr("Not reported", "Não informada").into())
}

/// O que copiar para o relato, com a versão do app e a revisão do teclado.
fn report(technical: &str, revision: Option<&Revision>) -> String {
    let mut lines = vec![format!("GF75 {}", update::installed())];
    if let Some(revision) = revision {
        lines.push(format!(
            "{}: {}",
            tr("USB Revision", "Revisão USB"),
            usb(revision)
        ));
    }
    lines.push(technical.to_owned());
    lines.join("\n")
}

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/br/dev/vinicgobbi/gf75/details_dialog.ui")]
    pub struct DetailsDialog {
        #[template_child]
        pub model_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub connection_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub revision_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub states_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub system_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub win_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub knob_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub refresh_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub notice_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub notice_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub report_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub technical_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub technical_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub reset_group: TemplateChild<adw::PreferencesGroup>,
        /// Texto do botão de copiar.
        pub report: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DetailsDialog {
        const NAME: &'static str = "Gf75DetailsDialog";
        type Type = super::DetailsDialog;
        type ParentType = adw::PreferencesDialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_callbacks();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for DetailsDialog {
        fn constructed(&self) {
            self.parent_constructed();
            self.reset_group.set_description(Some(reset_hint()));
        }
    }
    impl WidgetImpl for DetailsDialog {}
    impl AdwDialogImpl for DetailsDialog {}
    impl PreferencesDialogImpl for DetailsDialog {}

    #[gtk::template_callbacks]
    impl DetailsDialog {
        #[template_callback]
        fn refresh(&self) {
            let _ = self.refresh_button.activate_action("win.refresh", None);
        }

        #[template_callback]
        fn copy(&self) {
            let dialog = self.obj();
            dialog.clipboard().set_text(&self.report.borrow());
            dialog.add_toast(adw::Toast::new(tr("Copied", "Copiado")));
        }
    }
}

glib::wrapper! {
    pub struct DetailsDialog(ObjectSubclass<imp::DetailsDialog>)
        @extends adw::PreferencesDialog, adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl Default for DetailsDialog {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl DetailsDialog {
    /// Com a reação ao áudio nos LEDs, o teclado não é lido.
    pub fn set_reacting(&self, reacting: bool) {
        let refresh = &self.imp().refresh_button;
        refresh.set_sensitive(!reacting);
        refresh.set_tooltip_text(Some(if reacting {
            tr(
                "Not updated while the audio reaction controls the LEDs",
                "Sem atualização enquanto a reação ao áudio controla os LEDs",
            )
        } else {
            tr("Refresh", "Atualizar")
        }));
    }

    pub fn update(
        &self,
        status: &Status,
        revision: Option<&Revision>,
        states: States,
        failure: Option<&Error>,
    ) {
        let imp = self.imp();
        let summary = Summary::new(status, revision, states, failure);
        imp.technical_group.set_visible(summary.technical.is_some());
        if let Some(technical) = &summary.technical {
            imp.technical_label.set_label(technical);
            imp.report.replace(report(technical, revision));
        }
        let rows = [
            (&imp.system_row, summary.system),
            (&imp.win_row, summary.win),
            (&imp.knob_row, summary.knob),
        ];
        imp.states_group
            .set_visible(rows.iter().any(|(_, value)| value.is_some()));
        for (row, value) in rows {
            row.set_visible(value.is_some());
            row.set_subtitle(value.unwrap_or_default());
        }
        imp.model_row.set_subtitle(summary.model);
        imp.connection_row.set_subtitle(summary.connection);
        imp.revision_row.set_visible(summary.revision.is_some());
        imp.revision_row
            .set_subtitle(&summary.revision.unwrap_or_default());
        imp.reset_group.set_visible(summary.reset);
        imp.notice_group.set_visible(summary.notice.is_some());
        imp.report_group
            .set_visible(summary.notice.as_ref().is_some_and(|notice| notice.report));
        if let Some(notice) = summary.notice {
            imp.notice_group.set_title(notice.title);
            // Um rótulo, e não a descrição do grupo, que interpretaria marcação no
            // nome informado pelo teclado.
            imp.notice_label.set_label(notice.text);
        }
    }
}

/// O que o teste da janela confere.
#[cfg(test)]
impl DetailsDialog {
    pub fn refresh_button(&self) -> gtk::Button {
        self.imp().refresh_button.get()
    }

    pub fn system_row(&self) -> adw::ActionRow {
        self.imp().system_row.get()
    }

    /// O texto que o botão de copiar usa.
    pub fn copied(&self) -> String {
        self.imp().report.borrow().clone()
    }
}

#[cfg(test)]
mod tests {
    use gf75_core::{Lighting, Mismatch};

    use super::*;

    fn revision(usb: Option<&str>, known: bool) -> Revision {
        Revision {
            usb: usb.map(Into::into),
            known,
            ..Revision::default()
        }
    }

    const KNOWN: States = States {
        system: Some(System::Mac),
        win_locked: Some(true),
        knob: Some(KnobMode::Game),
    };

    #[test]
    fn mostra_so_os_estados_conhecidos() {
        let ready = Status::Ready(Lighting::fallback());
        let summary = Summary::new(&ready, None, KNOWN, None);
        assert_eq!(summary.system, Some("Mac"));
        assert!(summary.win.is_some() && summary.knob.is_some());
        let partial = States {
            knob: None,
            ..KNOWN
        };
        assert_eq!(Summary::new(&ready, None, partial, None).knob, None);
    }

    #[test]
    fn so_confirma_o_modelo_depois_da_leitura() {
        let tested = revision(Some("1100"), true);
        let ready = Summary::new(
            &Status::Ready(Lighting::fallback()),
            Some(&tested),
            States::default(),
            None,
        );
        assert_eq!(ready.model, "Epomaker x Aula F75");
        assert!(ready.revision.unwrap().starts_with("1100 ("));
        assert_eq!(ready.notice, None);
        assert!(ready.reset);
        for status in [
            Status::Reading,
            Status::NoPermission,
            Status::Failed(Error::Ambiguous(2)),
            Status::Receiver,
            Status::Bluetooth,
            Status::Disconnected,
        ] {
            let summary = Summary::new(&status, None, KNOWN, None);
            assert_ne!(summary.model, ready.model, "{status:?}");
            assert_eq!(summary.revision, None);
            assert_eq!(summary.notice, None);
            assert_eq!(
                (summary.system, summary.win, summary.knob),
                (None, None, None)
            );
        }
    }

    #[test]
    fn revisao_nao_testada_mostra_como_relatar() {
        for usb in [None, Some("1200")] {
            let found = revision(usb, false);
            let status = Status::Ready(Lighting::fallback());
            let summary = Summary::new(&status, Some(&found), States::default(), None);
            assert!(summary.revision.is_some());
            assert!(summary.notice.unwrap().report);
        }
    }

    /// Outro modelo pode ter a mesma revisão USB, que ali não foi testada.
    #[test]
    fn teclado_nao_reconhecido_mostra_o_motivo() {
        let found = revision(Some("1100"), true);
        let mismatch = Mismatch::Product(Some("Outro".into()));
        let summary = Summary::new(&Status::Unrecognized(mismatch), Some(&found), KNOWN, None);
        assert_eq!(summary.system, None);
        assert_eq!(summary.revision.as_deref(), Some("1100"));
        assert!(!summary.reset, "o atalho é do F75");
        let notice = summary.notice.unwrap();
        assert!(!notice.text.contains("Outro") && !notice.report);
        assert!(summary.technical.unwrap().contains("Outro"));
    }

    /// Mesmo depois de o teclado voltar a responder, para dar tempo do relato.
    #[test]
    fn a_ultima_falha_vai_para_o_relato() {
        let error = Error::Hid("sem resposta".into());
        let found = revision(Some("1100"), true);
        let ready = Status::Ready(Lighting::fallback());
        let summary = Summary::new(&ready, Some(&found), KNOWN, Some(&error));
        let technical = summary.technical.unwrap();
        assert!(technical.contains("sem resposta"));
        let text = report(&technical, Some(&found));
        assert!(text.contains(env!("CARGO_PKG_VERSION")) && text.contains("1100"));
        assert!(text.ends_with(&technical));
    }
}
