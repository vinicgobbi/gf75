// SPDX-License-Identifier: GPL-3.0-or-later

//! Janela com as versões novas e as notas de cada uma.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gf75_core::{Block, Channel, Release, Span, Updates, Version};
use gtk::glib;

use crate::feedback::open_link;
use crate::i18n::{tr, tr_with};

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/br/dev/vinicgobbi/gf75/news_dialog.ui")]
    pub struct NewsDialog {
        #[template_child]
        pub content_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub introduction_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub skip_button: TemplateChild<gtk::Button>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for NewsDialog {
        const NAME: &'static str = "Gf75NewsDialog";
        type Type = super::NewsDialog;
        type ParentType = adw::Dialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for NewsDialog {}
    impl WidgetImpl for NewsDialog {}
    impl AdwDialogImpl for NewsDialog {}
}

glib::wrapper! {
    pub struct NewsDialog(ObjectSubclass<imp::NewsDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl NewsDialog {
    /// `ignore` recebe a versão mais nova quando o usuário não quer mais o aviso dela.
    pub fn new(
        updates: &Updates,
        installed: &Version,
        channel: Channel,
        ignore: impl Fn(&Version) + 'static,
    ) -> Self {
        let dialog: Self = glib::Object::new();
        let imp = dialog.imp();
        imp.introduction_label
            .set_label(&introduction(installed, channel));
        for release in &updates.releases {
            imp.content_box.append(&section(release));
        }

        // Já ignorada, não há o que oferecer.
        let latest = updates.latest().filter(|_| updates.notify).cloned();
        imp.skip_button.set_visible(latest.is_some());
        if let Some(latest) = latest {
            let weak = dialog.downgrade();
            imp.skip_button.connect_clicked(move |_| {
                ignore(&latest);
                if let Some(dialog) = weak.upgrade() {
                    dialog.close();
                }
            });
        }
        dialog
    }
}

/// Versão instalada e como atualizar.
fn introduction(installed: &Version, channel: Channel) -> String {
    let version = installed.to_string();
    match channel {
        // TRANSLATORS: leave the last sentence out in Portuguese.
        Channel::Release => tr_with(
            "You have version {version}. To update, download the new .deb or .rpm package from the release page and install it. The notes below are in Portuguese.",
            &[("version", &version)],
        ),
        // TRANSLATORS: leave the last sentence out in Portuguese.
        _ => tr_with(
            "You have version {version}. To update, get the new source code and install it again. The notes below are in Portuguese.",
            &[("version", &version)],
        ),
    }
}

fn section(release: &Release) -> gtk::Box {
    let title = gtk::Label::builder()
        .label(release.version.to_string())
        .xalign(0.0)
        .css_classes(["title-2"])
        .accessible_role(gtk::AccessibleRole::Heading)
        .build();
    let heading = gtk::Box::new(gtk::Orientation::Vertical, 0);
    heading.set_hexpand(true);
    heading.append(&title);
    if let Some(date) = release.date.as_deref().and_then(format_date) {
        heading.append(
            &gtk::Label::builder()
                .label(date)
                .xalign(0.0)
                .css_classes(["dim-label", "caption"])
                .build(),
        );
    }

    let open = gtk::Button::builder()
        .label(tr("Release Page"))
        .tooltip_text(tr("Open in Browser"))
        .valign(gtk::Align::Center)
        .build();
    // Há um botão por versão, todos com o mesmo texto na tela, que valeria sobre o
    // nome dado aqui.
    open.reset_relation(gtk::AccessibleRelation::LabelledBy);
    open.update_property(&[gtk::accessible::Property::Label(&tr_with(
        "Release Page {version}",
        &[("version", &release.version.to_string())],
    ))]);
    let url = release.url.clone();
    open.connect_clicked(move |button| open_from(button, &url));

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    top.append(&heading);
    top.append(&open);
    let section = gtk::Box::new(gtk::Orientation::Vertical, 6);
    section.append(&top);
    if release.notes.is_empty() {
        let empty = paragraph(tr("No notes for this version"));
        empty.add_css_class("dim-label");
        section.append(&empty);
    }
    for block in &release.notes {
        section.append(&show(block));
    }
    section
}

/// Abre um link de dentro da janela, que também mostra a falha.
fn open_from(widget: &impl IsA<gtk::Widget>, url: &str) {
    let toasts = widget
        .ancestor(adw::ToastOverlay::static_type())
        .and_downcast::<adw::ToastOverlay>();
    if let Some(toasts) = toasts {
        open_link(&toasts, url);
    }
}

/// A data no formato do idioma do sistema.
fn format_date(date: &str) -> Option<glib::GString> {
    let mut parts = date.split('-').map(|part| part.parse::<i32>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    glib::DateTime::from_local(year, month, day, 0, 0, 0.0)
        .ok()?
        .format("%x")
        .ok()
}

fn show(block: &Block) -> gtk::Widget {
    match block {
        Block::Heading(text) => {
            let label = paragraph(&markup(text));
            label.add_css_class("heading");
            label.set_margin_top(6);
            label.set_accessible_role(gtk::AccessibleRole::Heading);
            label.upcast()
        }
        Block::Paragraph(text) => paragraph(&markup(text)).upcast(),
        Block::Item {
            depth,
            number,
            text,
        } => {
            let marker = gtk::Label::builder()
                .label(number.map_or_else(|| "•".to_owned(), |number| format!("{number}.")))
                .valign(gtk::Align::Start)
                .build();
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.set_margin_start(6 + 18 * i32::try_from(*depth).unwrap_or(0).min(4));
            row.append(&marker);
            row.append(&paragraph(&markup(text)));
            row.upcast()
        }
        Block::Code(code) => {
            let label = paragraph(&format!("<tt>{}</tt>", glib::markup_escape_text(code)));
            label.set_margin_start(6);
            label.upcast()
        }
    }
}

fn paragraph(markup: &str) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(markup)
        .use_markup(true)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .hexpand(true)
        .build();
    label.connect_activate_link(|label, url| {
        open_from(label, url);
        glib::Propagation::Stop
    });
    label
}

/// Marcação do Pango, com o texto sempre escapado.
fn markup(text: &[Span]) -> String {
    text.iter()
        .map(|span| {
            let mut markup = glib::markup_escape_text(&span.text).to_string();
            for (active, tag) in [(span.code, "tt"), (span.italic, "i"), (span.bold, "b")] {
                if active {
                    markup = format!("<{tag}>{markup}</{tag}>");
                }
            }
            match &span.link {
                Some(link) => {
                    format!(
                        r#"<a href="{}">{markup}</a>"#,
                        glib::markup_escape_text(link)
                    )
                }
                None => markup,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapa_o_texto_e_os_links() {
        let span = |text: &str| Span {
            text: text.into(),
            ..Span::default()
        };
        let text = [
            Span {
                bold: true,
                italic: true,
                ..span("a<b")
            },
            Span {
                code: true,
                ..span(" & ")
            },
            Span {
                link: Some("https://a.b/?c=1&d=\"".into()),
                ..span("ver")
            },
        ];
        assert_eq!(
            markup(&text),
            "<b><i>a&lt;b</i></b><tt> &amp; </tt>\
             <a href=\"https://a.b/?c=1&amp;d=&quot;\">ver</a>"
        );
    }
}
