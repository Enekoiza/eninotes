//! Every user-facing string (es-ES, NFR-13), kept in one place.
use eninotes_proto::McpTool;
use eninotes_sync::Failure;
use jiff::{Timestamp, tz::TimeZone};

pub const WINDOW_TITLE: &str = "Eninotes";
pub const DROP_HERE: &str = "Soltar aquí";
pub const SELECT_A_NOTE: &str = "Selecciona una nota";
use eninotes_store::Error;
pub use eninotes_store::text::{INBOX, copy_title};
pub const NEW_NOTE: &str = "Nueva nota";
pub const UNTITLED: &str = "Sin título";
pub const ERROR: &str = "No se ha podido completar la operación";

/// What failed, for the user; the technical detail goes to the log.
pub fn error(error: &Error) -> String {
    let reason = match error {
        Error::Database(_) | Error::Migration(_) => "ha fallado la base de datos",
        Error::Io(_) => "no se puede leer o escribir el fichero",
        Error::Corrupt(_) => "hay datos que no se pueden leer",
        Error::InvalidName => "el nombre del cuaderno no es válido",
        Error::TitleTooLong => "el título es demasiado largo",
        Error::BodyTooLarge => "la nota supera el límite de 1 MB",
        Error::InboxIsPermanent => "la Entrada no se puede eliminar",
        Error::NotFound => "ya no existe",
    };
    format!("{ERROR}: {reason}")
}

/// A count as es-ES writes it: grouped with dots from five digits on.
pub fn number(value: usize) -> String {
    let digits = value.to_string();
    if digits.len() < 5 {
        return digits;
    }
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    grouped
}
pub const DISMISS: &str = "Cerrar";

/// Shown, before closing, when the notes cannot be opened.
pub fn startup_failed(folder: &str) -> String {
    format!(
        "No se han podido abrir las notas guardadas en «{folder}». Puede que el archivo esté dañado o que no se pueda escribir en esa carpeta. Eninotes se cerrará."
    )
}

const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
];

/// A stored timestamp as `5 dic 2026, 10:00` in the given zone.
pub fn date_time(timestamp: &str, zone: &TimeZone) -> String {
    let Ok(timestamp) = timestamp.parse::<Timestamp>() else {
        return String::new();
    };
    let time = zone.to_datetime(timestamp);
    format!(
        "{} {} {}, {:02}:{:02}",
        time.day(),
        MONTHS[time.month() as usize - 1],
        time.year(),
        time.hour(),
        time.minute()
    )
}

pub const NEW_NOTEBOOK: &str = "Nueva libreta";
pub const NOTEBOOK_NAME: &str = "Nombre de la libreta";
pub const RENAME: &str = "Cambiar nombre";
pub const COLOUR: &str = "Color";
pub const NO_COLOUR: &str = "Sin color";
pub const DELETE: &str = "Eliminar";
pub const CONFIRM_DELETE: &str = "Mover a la papelera";
pub const CANCEL: &str = "Cancelar";
pub const SAVE: &str = "Guardar";
pub const CLOSE_UNSAVED: &str = "No se han podido guardar los últimos cambios de la nota abierta. Si cierras ahora, se perderán.";
pub const CLOSE_ANYWAY: &str = "Cerrar sin guardar";
pub const MOVE_TO: &str = "Mover a";

/// Notebook colours (FR-NB-07): name and `#RRGGBB`.
pub const COLOURS: [(&str, &str); 6] = [
    ("Rojo", "#EF4444"),
    ("Naranja", "#F97316"),
    ("Amarillo", "#EAB308"),
    ("Verde", "#22C55E"),
    ("Azul", "#3B82F6"),
    ("Morado", "#A855F7"),
];

pub fn note_count(count: usize) -> String {
    if count == 1 {
        "1 nota".to_owned()
    } else {
        format!("{} notas", number(count))
    }
}

pub fn confirm_delete_notebook(name: &str) -> String {
    format!("¿Mover a la papelera la libreta «{name}» y todas sus notas?")
}

pub const EDIT: &str = "Editar";
pub const PREVIEW: &str = "Vista previa";
pub const TITLE_FIELD: &str = "Título";
pub const BODY_FIELD: &str = "Texto en Markdown";
pub const BODY_NEAR_LIMIT: &str = "La nota está cerca del límite de 1 MB";
pub const BODY_FULL: &str = "La nota ha llegado al límite de 1 MB: no cabe ese texto";

pub const PIN: &str = "Fijar";
pub const UNPIN: &str = "Dejar de fijar";
pub const PINNED: &str = "Fijada";
pub const FROM_CLAUDE: &str = "Escrita con Claude";
/// What the badge itself shows.
pub const FROM_CLAUDE_BADGE: &str = "Claude";
pub const DUPLICATE: &str = "Duplicar";
pub const SEARCH: &str = "Buscar";
pub const ONLY_THIS_NOTEBOOK: &str = "Solo en esta libreta";
pub const NO_RESULTS: &str = "No hay resultados";
pub const TRASH: &str = "Papelera";
pub const TRASH_EMPTY: &str = "La papelera está vacía";
pub const TRASH_HINT: &str = "Los elementos se eliminan definitivamente a los 30 días";
pub const EMPTY_TRASH: &str = "Vaciar papelera";
pub const CONFIRM_EMPTY_TRASH: &str = "¿Eliminar definitivamente todo lo que hay en la papelera?";
pub const DELETE_FOR_GOOD: &str = "Eliminar definitivamente";

pub fn restore(name: &str) -> String {
    format!("Restaurar «{name}»")
}

pub fn result_label(title: &str, notebook: &str) -> String {
    format!("{title}, en {notebook}")
}

pub fn notebook_in_trash(name: &str, notes: usize) -> String {
    format!("Libreta «{name}» ({})", note_count(notes))
}
pub const RESTORE: &str = "Restaurar";

pub const ABOUT: &str = "Acerca de";
pub const ABOUT_NOTICE: &str = "Eninotes está hecha con Slint, bajo su licencia gratuita (royalty-free). Más información en https://slint.dev";

pub const THEME: &str = "Tema";
pub const THEME_SYSTEM: &str = "Del sistema";
pub const THEME_LIGHT: &str = "Claro";
pub const THEME_DARK: &str = "Oscuro";

pub const EXPORT: &str = "Exportar…";
pub const IMPORT: &str = "Importar…";
pub const EXPORT_ALL: &str = "Exportar todo…";

pub fn exported(count: usize) -> String {
    format!("Exportado: {}", note_count(count))
}

pub fn imported(count: usize, skipped: &[String]) -> String {
    let mut message = format!("Importado: {}", note_count(count));
    if !skipped.is_empty() {
        message.push_str(&format!(". Sin importar: {}", skipped.join(", ")));
    }
    message
}

pub const CAPTURE: &str = "Captura rápida";
pub const CAPTURE_TITLE_FIELD: &str = "Título de la captura";
pub const CAPTURE_BODY_FIELD: &str = "Texto de la captura";
pub const CAPTURE_HINT: &str = "Se guarda en «Entrada». Ctrl+Intro guarda; Esc descarta.";
pub const HOTKEY_UNAVAILABLE: &str =
    "No se ha podido registrar el atajo Ctrl+Mayús+Alt+N de la captura rápida";

pub const SYNC_SYNCED: &str = "Sincronizado";
pub const SYNC_SYNCING: &str = "Sincronizando…";
pub const SYNC_OFFLINE: &str = "Sin conexión";
pub const SYNC_SIGNED_OUT: &str = "La sesión ha caducado: vuelve a iniciarla";
pub const SYNC_NOW: &str = "Sincronizar ahora";
pub const SIGN_IN: &str = "Iniciar sesión…";
pub const SIGN_OUT: &str = "Cerrar sesión";

pub fn downloading(received: usize) -> String {
    format!("Descargando tus notas… {} recibidas", number(received))
}

pub const DEVICES: &str = "Dispositivos";
pub const DEVICES_LOADING: &str = "Consultando los dispositivos…";
pub const DEVICES_OFFLINE: &str = "No se puede conectar con el servidor";
pub const DEVICES_SIGNED_OUT: &str = "La sesión ha caducado: vuelve a iniciar sesión";
pub const THIS_DEVICE: &str = "este PC";
pub const DEVICE_REVOKED: &str = "revocado";
pub const REVOKE_DEVICE: &str = "Revocar";
pub const REVOKE_DEVICE_CONFIRM: &str = "Revocar dispositivo";
pub const CLOSE: &str = "Cerrar";

pub fn confirm_revoke_device(name: &str) -> String {
    format!("¿Revocar «{name}»? Dejará de sincronizar; sus notas se quedan en ese PC.")
}

pub fn devices_failed(failure: Failure) -> String {
    format!("No se ha podido completar: {}", failure_reason(failure))
}

pub const UPDATE_INSTALL: &str = "Instalar y reiniciar";
pub const UPDATE_INSTALLING: &str = "Instalando la actualización…";
pub const UPDATE_FAILED: &str = "No se ha podido instalar la actualización";
pub const UPDATE_RETRY: &str = "Reintentar";
pub const UPDATE_UNSAVED: &str =
    "No se puede instalar la actualización mientras la nota abierta no se haya guardado";

pub fn update_available(version: &str) -> String {
    format!("Hay una versión nueva: {version}")
}

/// Why a sync or a sign-in failed, in words for the user.
pub fn failure_reason(failure: Failure) -> String {
    match failure {
        Failure::Rejected(status) => {
            format!("el servidor ha rechazado la petición (código {status})")
        }
        Failure::Credentials => {
            "no se ha podido usar el Administrador de credenciales de Windows".to_owned()
        }
        Failure::Store => "no se han podido leer o guardar las notas en este equipo".to_owned(),
        Failure::Unexpected => "ha ocurrido un error inesperado".to_owned(),
    }
}

pub fn sync_error(failure: Failure) -> String {
    format!("Error de sincronización: {}", failure_reason(failure))
}

pub const SERVER_URL: &str = "Dirección del servidor";
pub const EMAIL: &str = "Correo electrónico";
pub const PASSWORD: &str = "Contraseña";
pub const DEVICE_NAME: &str = "Nombre de este PC";
pub const SIGN_IN_BUTTON: &str = "Entrar";
pub const SIGN_IN_REFUSED: &str = "El correo o la contraseña no son correctos";
pub const SIGN_IN_OFFLINE: &str = "No se puede conectar con el servidor";
pub const SIGN_IN_INSECURE: &str = "La dirección del servidor debe empezar por https://. Solo se admite http:// para un servidor en este mismo equipo.";
pub const SIGNING_IN: &str = "Entrando…";

pub const SIGN_IN_REPLACED: &str =
    "La sesión ha cambiado mientras se iniciaba: vuelve a intentarlo";

pub fn sign_in_failed(failure: Failure) -> String {
    format!(
        "No se ha podido iniciar sesión: {}",
        failure_reason(failure)
    )
}

pub const MCP: &str = "Integración con Claude";
pub const MCP_HEADING: &str = "Acceso de Claude a tus notas";
pub const MCP_SIGN_IN_FIRST: &str = "Inicia sesión para configurar la integración con Claude";
pub const MCP_LOADING: &str = "Consultando el servidor…";
pub const MCP_RELOAD: &str = "Actualizar";
pub const MCP_OFF: &str = "Desactivada: Claude no puede acceder a tus notas desde tus equipos";
pub const MCP_ENABLE: &str = "Activar y generar clave";
pub const MCP_ROTATE: &str = "Generar otra clave";
pub const MCP_ROTATE_HINT: &str = "La clave anterior deja de funcionar en todos los equipos";
pub const MCP_DISABLE: &str = "Desactivar";
pub const MCP_CONFIRM_DISABLE: &str = "¿Desactivar la integración? La clave dejará de funcionar al instante en todos los equipos. \
     El acceso de claude.ai no cambia.";
pub const MCP_DISABLE_CONFIRM: &str = "Desactivar ahora";
pub const MCP_KEY_SHOWN: &str =
    "Esta clave solo se muestra ahora. Cópiala si vas a usar Claude en otro equipo.";
pub const MCP_COPY_KEY: &str = "Copiar clave";
pub const MCP_PASTE_HINT: &str = "Este equipo no tiene la clave actual. Pégala o genera otra.";
pub const MCP_PASTE_FIELD: &str = "Clave existente";
pub const MCP_PASTE: &str = "Usar en este equipo";
pub const MCP_WRONG_KEY: &str = "Esa no es la clave actual";
pub const MCP_NOTEBOOKS: &str = "Libretas";
pub const MCP_READ: &str = "Leer";
pub const MCP_WRITE: &str = "Escribir";
pub const MCP_DEFAULT_NOTEBOOK: &str = "Libreta para las notas nuevas";
pub const MCP_TOOLS: &str = "Herramientas";
pub const MCP_MAX_KB: &str = "Máximo por escritura (KB)";
pub const MCP_PER_MINUTE: &str = "Escrituras por minuto";
pub const MCP_BAD_LIMITS: &str =
    "El máximo por escritura va de 1 a 1024 KB y las escrituras por minuto, de 1 a 600";
pub const MCP_SAVE: &str = "Guardar cambios";
pub const MCP_CONNECT: &str = "Conectar Claude en este equipo";
pub const MCP_COPY_DESKTOP: &str = "Copiar configuración de Claude Desktop";
pub const MCP_COPY_CODE: &str = "Copiar comando de Claude Code";
pub const MCP_REMOTE: &str = "Conector de claude.ai";
pub const MCP_REMOTE_OFF: &str = "claude.ai no tiene acceso a tus notas";
pub const MCP_REMOTE_ENABLE: &str = "Generar clave para claude.ai";
pub const MCP_REMOTE_ROTATE: &str = "Cambiar la clave de claude.ai";
pub const MCP_REMOTE_ROTATE_HINT: &str = "Habrá que pegar la nueva en claude.ai";
pub const MCP_REMOTE_REVOKE: &str = "Revocar el acceso de claude.ai";
pub const MCP_CONFIRM_REMOTE_REVOKE: &str = "¿Revocar el acceso de claude.ai? Su clave dejará de \
     funcionar al instante. La de tus equipos no cambia.";
pub const MCP_REMOTE_REVOKE_CONFIRM: &str = "Revocar ahora";
pub const MCP_REMOTE_KEY_SHOWN: &str = "Esta clave solo se muestra ahora. En claude.ai, añade un \
     conector personalizado con la URL, elige «API key» y pégala como «Authorization: Bearer». \
     Si no aparece «API key», elige «No sign-in» y, en «Request headers», añade «authorization» \
     con el valor «Bearer » seguido de la clave.";
pub const MCP_COPY_REMOTE_KEY: &str = "Copiar clave de claude.ai";
pub const MCP_COPY_REMOTE_URL: &str = "Copiar URL del conector";
pub const MCP_ACTIVITY: &str = "Actividad reciente";
pub const MCP_BY_LOCAL: &str = "Tus equipos";
pub const MCP_BY_REMOTE: &str = "claude.ai";
pub const MCP_NO_ACTIVITY: &str = "Todavía no hay actividad";

pub fn mcp_enabled(hint: &str) -> String {
    format!("Activada. La clave termina en «{hint}»")
}

pub fn mcp_remote_enabled(hint: &str) -> String {
    format!("claude.ai puede acceder con la clave que termina en «{hint}»")
}

pub fn mcp_may_read(notebook: &str) -> String {
    format!("Leer «{notebook}»")
}

pub fn mcp_may_write(notebook: &str) -> String {
    format!("Escribir en «{notebook}»")
}

pub fn mcp_tool(tool: McpTool) -> &'static str {
    match tool {
        McpTool::ListNotebooks => "Listar libretas",
        McpTool::SearchNotes => "Buscar notas",
        McpTool::GetNote => "Leer una nota",
        McpTool::CreateNote => "Crear notas",
        McpTool::AppendToNote => "Añadir texto a una nota",
        McpTool::UpdateNote => "Reemplazar una nota",
        McpTool::CreateNotebook => "Crear libretas",
    }
}

/// One line of the activity log: when, which key, which tool and what.
pub fn mcp_activity(at: i64, remote: bool, tool: McpTool, title: &str, zone: &TimeZone) -> String {
    let when = Timestamp::from_second(at)
        .map(|at| date_time(&at.to_string(), zone))
        .unwrap_or_default();
    let title = if title.is_empty() { UNTITLED } else { title };
    let by = if remote { MCP_BY_REMOTE } else { MCP_BY_LOCAL };
    format!("{when} · {by} · {} · {title}", mcp_tool(tool))
}

pub fn mcp_failed(failure: Failure) -> String {
    format!("No se ha podido completar: {}", failure_reason(failure))
}
