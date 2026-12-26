// SPDX-License-Identifier: GPL-3.0-or-later

//! Janela com as informações do app, vindas do metainfo.

use gtk::gio;

use crate::i18n::tr;
use crate::resources::METAINFO;

pub fn about_dialog() -> adw::AboutDialog {
    let version = env!("CARGO_PKG_VERSION");
    let metainfo = gio::resources_lookup_data(METAINFO, gio::ResourceLookupFlags::NONE)
        .expect("metainfo nos recursos");
    let release = find_release(&String::from_utf8_lossy(&metainfo), version);
    let dialog = adw::AboutDialog::from_appdata(METAINFO, release.as_deref());
    // O metainfo diz a versão mais nova, e na forma do AppStream.
    dialog.set_version(version);
    if !dialog.release_notes().is_empty() {
        dialog.set_release_notes_version(version);
    }
    dialog.set_comments(tr(
        "Lighting control for the Epomaker x Aula F75 keyboard.\n\n\
             Independent project, not affiliated with Epomaker or Aula.",
        "Controle da iluminação do teclado Epomaker x Aula F75.\n\n\
             Projeto independente, sem vínculo com Epomaker ou Aula.",
    ));
    dialog.set_copyright("© 2026 Vinícius Gobbi");
    dialog
}

/// A versão como está no metainfo, em que as de teste usam til. `None` se ela não
/// está lá: a libadwaita trataria a falta como um erro.
fn find_release(metainfo: &str, version: &str) -> Option<String> {
    let version = version.replace('-', "~");
    metainfo
        .contains(&format!("<release version=\"{version}\""))
        .then_some(version)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::i18n::is_portuguese;

    #[test]
    fn encontra_as_versoes_de_teste() {
        let metainfo = r#"<release version="0.8.0~beta.1" date=""/><release version="0.7.0"/>"#;
        let find = |version| find_release(metainfo, version);
        assert_eq!(find("0.8.0-beta.1").as_deref(), Some("0.8.0~beta.1"));
        assert_eq!(find("0.7.0").as_deref(), Some("0.7.0"));
        assert_eq!(find("0.8.0"), None);
    }

    /// Chamado pelo teste com sessão gráfica, em `window`.
    pub fn check_about() {
        let dialog = about_dialog();
        assert_eq!(dialog.application_name(), "GF75");
        assert_eq!(dialog.application_icon(), crate::APP_ID);
        assert_eq!(dialog.version(), env!("CARGO_PKG_VERSION"));
        assert_eq!(dialog.license_type(), gtk::License::Gpl30);
        assert!(dialog.issue_url().ends_with("/issues"));

        // Um idioma só no metainfo, o mesmo do app.
        let data = gio::resources_lookup_data(METAINFO, gio::ResourceLookupFlags::NONE).unwrap();
        let metainfo = String::from_utf8_lossy(&data);
        assert!(!metainfo.contains("xml:lang"));
        assert_eq!(
            metainfo.contains("<summary>Controle a iluminação"),
            is_portuguese()
        );
    }
}
