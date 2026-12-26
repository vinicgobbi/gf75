// SPDX-License-Identifier: GPL-3.0-or-later

//! Segundo plano e início automático com a sessão.
//!
//! No Flatpak, quem decide é o portal do sistema. Fora dele, o portal não
//! funciona: o segundo plano é livre e o início automático é um arquivo na
//! pasta do usuário.

use std::path::{Path, PathBuf};

use ashpd::desktop::background::Background;
use gtk::glib;

use crate::{APP_ID, i18n::tr, preferences::Preferences};

/// Argumento para abrir o app sem mostrar a janela.
pub const BACKGROUND_OPTION: &str = "background";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Background,
    Autostart(bool),
}

/// Se o app inicia com a sessão. Fora do Flatpak vale o arquivo, que também
/// pode ser removido por outros programas. Um arquivo que aponta para um
/// programa que não existe mais é ignorado pela sessão, e aqui também.
pub fn autostart_enabled(preferences: &Preferences) -> bool {
    if ashpd::is_sandboxed() {
        preferences.autostart()
    } else {
        registered_program(&autostart_file()).is_some_and(|program| program.exists())
    }
}

/// Se o app mudou de lugar (reinstalado em outra pasta, por exemplo), o
/// arquivo de início automático passa a apontar para o lugar atual. Um
/// arquivo cujo programa ainda existe fica como está.
pub fn repair_autostart() {
    if ashpd::is_sandboxed() {
        return;
    }
    let result = std::env::current_exe()
        .map_err(|error| error.to_string())
        .and_then(|current| repair(&autostart_file(), &current));
    if let Err(error) = result {
        glib::g_warning!(
            "gf75",
            "Não foi possível corrigir o início automático: {error}"
        );
    }
}

fn repair(file: &Path, current: &Path) -> Result<(), String> {
    match registered_program(file) {
        Some(program) if !program.exists() => create_autostart(file, current),
        _ => Ok(()),
    }
}

/// Pede a mudança ao sistema. O erro já vem pronto para mostrar ao usuário.
pub async fn request(request: Request, preferences: &Preferences) -> Result<(), String> {
    if ashpd::is_sandboxed() {
        // O pedido sempre define os dois; o que não mudou é repetido.
        let autostart = match request {
            Request::Autostart(on) => on,
            Request::Background => preferences.autostart(),
        };
        return ask_portal(request, autostart).await;
    }
    match request {
        Request::Background => Ok(()),
        Request::Autostart(true) => std::env::current_exe()
            .map_err(|error| error.to_string())
            .and_then(|program| create_autostart(&autostart_file(), &program))
            .map_err(|error| autostart_failed(&error)),
        Request::Autostart(false) => {
            remove_autostart(&autostart_file()).map_err(|error| autostart_failed(&error))
        }
    }
}

/// O detalhe fica só no log.
fn autostart_failed(error: &str) -> String {
    glib::g_warning!("gf75", "Início automático: {error}");
    tr(
        "Could not change this option. Try again.",
        "Não foi possível mudar esta opção. Tente de novo.",
    )
    .to_owned()
}

async fn ask_portal(request: Request, autostart: bool) -> Result<(), String> {
    let reply = async {
        Background::request()
            .reason(tr(
                "Keep the keyboard color in sync with the system accent color",
                "Manter a cor do teclado igual à cor de destaque do sistema",
            ))
            .auto_start(autostart)
            .command(["gf75", "--background"])
            .send()
            .await?
            .response()
    }
    .await;
    match reply {
        Ok(reply) => {
            let granted = match request {
                Request::Background => reply.run_in_background(),
                Request::Autostart(on) => reply.auto_start() == on,
            };
            granted.then_some(()).ok_or_else(|| {
                tr(
                    "Not allowed. Check the app permissions in Settings.",
                    "Não autorizado. Veja as permissões do app nas Configurações.",
                )
                .to_owned()
            })
        }
        Err(ashpd::Error::Response(_)) => Err(tr(
            "Not allowed. Check the app permissions in Settings.",
            "Não autorizado. Veja as permissões do app nas Configurações.",
        )
        .to_owned()),
        Err(error) => {
            glib::g_warning!("gf75", "Portal de segundo plano: {error}");
            Err(tr(
                "The system did not respond. Try again.",
                "O sistema não respondeu. Tente de novo.",
            )
            .to_owned())
        }
    }
}

fn autostart_file() -> PathBuf {
    glib::user_config_dir()
        .join("autostart")
        .join(format!("{APP_ID}.desktop"))
}

/// O programa que o arquivo de início automático abre, se o arquivo existe.
fn registered_program(file: &Path) -> Option<PathBuf> {
    let entry = glib::KeyFile::new();
    entry.load_from_file(file, glib::KeyFileFlags::NONE).ok()?;
    entry
        .string("Desktop Entry", "TryExec")
        .ok()
        .map(|program| PathBuf::from(program.as_str()))
}

fn create_autostart(file: &Path, program: &Path) -> Result<(), String> {
    let program = program.to_str().ok_or("caminho do programa inválido")?;
    // O Linux acrescenta isto se o programa foi atualizado enquanto rodava.
    let program = program.strip_suffix(" (deleted)").unwrap_or(program);

    let entry = glib::KeyFile::new();
    let set = |key: &str, value: &str| entry.set_string("Desktop Entry", key, value);
    set("Type", "Application");
    set("Name", "GF75");
    set("Exec", &format!("{} --{BACKGROUND_OPTION}", quote(program)));
    // Se o app for desinstalado, a sessão ignora o arquivo.
    set("TryExec", program);
    set("Icon", APP_ID);

    if let Some(directory) = file.parent() {
        std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    }
    entry.save_to_file(file).map_err(|error| error.to_string())
}

fn remove_autostart(file: &Path) -> Result<(), String> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}

/// Aspas e escapes que a especificação de arquivos `.desktop` pede em `Exec`.
fn quote(argument: &str) -> String {
    let mut quoted = String::from('"');
    for character in argument.chars() {
        match character {
            '"' | '`' | '$' | '\\' => quoted.push('\\'),
            '%' => quoted.push('%'),
            _ => {}
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cria_e_remove_o_inicio_automatico() {
        let directory = std::env::temp_dir().join(format!("gf75-teste-{}", std::process::id()));
        let file = directory.join("autostart/teste.desktop");
        create_autostart(&file, Path::new("/opt/meu app/gf75 (deleted)")).unwrap();

        let entry = glib::KeyFile::new();
        entry
            .load_from_file(&file, glib::KeyFileFlags::NONE)
            .unwrap();
        let get = |key| entry.string("Desktop Entry", key).unwrap();
        assert_eq!(get("Exec"), "\"/opt/meu app/gf75\" --background");
        assert_eq!(get("TryExec"), "/opt/meu app/gf75");
        assert_eq!(
            registered_program(&file),
            Some(PathBuf::from("/opt/meu app/gf75"))
        );

        remove_autostart(&file).unwrap();
        assert!(!file.exists());
        remove_autostart(&file).expect("remover de novo não é erro");
        assert_eq!(registered_program(&file), None);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn corrige_o_programa_que_mudou_de_lugar() {
        let directory = std::env::temp_dir().join(format!("gf75-reparo-{}", std::process::id()));
        let file = directory.join("autostart/teste.desktop");
        let current = std::env::current_exe().unwrap();

        repair(&file, &current).unwrap();
        assert!(!file.exists(), "sem arquivo, nada é criado");

        create_autostart(&file, Path::new("/caminho/que/nao/existe/gf75")).unwrap();
        repair(&file, &current).unwrap();
        assert_eq!(registered_program(&file), Some(current.clone()));

        let other = directory.join("outro-gf75");
        std::fs::write(&other, "").unwrap();
        create_autostart(&file, &other).unwrap();
        repair(&file, &current).unwrap();
        assert_eq!(
            registered_program(&file),
            Some(other),
            "programa existente fica"
        );

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn protege_caracteres_especiais() {
        assert_eq!(quote(r#"/a"b$c`d\e%f"#), r#""/a\"b\$c\`d\\e%%f""#);
    }
}
