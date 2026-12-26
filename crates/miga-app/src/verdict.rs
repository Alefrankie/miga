//! The inspector's verdict: title, the action offered and the explanation
//! (ui_spec.md, "Detail branches").

use crate::state::{Decisions, State, map_state};
use miga_model::{Map, NodeId};

pub struct Verdict {
    /// Shown on the decision card; usually the state label.
    pub title: String,
    pub state: State,
    /// Long text of the confirm action, when one is offered.
    pub action: Option<&'static str>,
    pub detail: String,
}

impl Verdict {
    /// The action button's text: long confirmations become "Confirmar".
    pub fn button(&self) -> Option<&'static str> {
        self.action.map(|a| match a {
            "Retirar mi confirmación" => "Quitar de la selección",
            "Conservar esta copia" | "Cambiar la copia elegida" => a,
            _ => "Marcar para eliminar",
        })
    }

    /// `Confirmar significa: «…».` when the button shortens the action.
    pub fn hint(&self) -> Option<String> {
        let (a, b) = (self.action?, self.button()?);
        (b == "Marcar para eliminar").then(|| format!("Marcar no elimina todavía. {a}."))
    }

    /// First sentence of the explanation, or the title.
    pub fn reason(&self) -> String {
        let end = self.detail.char_indices().find(|&(i, ch)| {
            ch == '\n' || (matches!(ch, '.' | '!' | '?') && self.detail[i + 1..].starts_with(char::is_whitespace))
        });
        match end {
            Some((i, '\n')) => self.detail[..i].to_string(),
            Some((i, _)) => self.detail[..=i].to_string(),
            None if !self.detail.is_empty() => self.detail.clone(),
            None => self.title.clone(),
        }
    }
}

pub fn verdict(map: &Map, id: NodeId, d: &Decisions, usage: &[String]) -> Verdict {
    let n = &map.nodes[id];
    let state = map_state(map, id, d);
    let safe = state == State::Safe;
    let mut v = Verdict { title: state.label().into(), state, action: None, detail: String::new() };
    let undo = |long: &'static str| if safe { "Retirar mi confirmación" } else { long };
    if d.usage.contains(&id) {
        v.title = "Conservar: uso detectado por Windows".into();
        let mut owners = usage.to_vec();
        owners.sort();
        v.detail = format!(
            "Windows muestra un ejecutable o módulo cargado en esta ruta o dentro de ella.\n\nProcesos ({}):\n{}",
            owners.len(),
            owners.join("\n")
        );
    } else if let Some(app) = map.installation(id) {
        v.title = "Conservar: aplicación registrada".into();
        v.detail = format!("Windows registra esta ruta como parte de {app}. Usa la desinstalación de Windows si quieres retirar el programa.");
    } else if n.app_cache {
        let app = map.parent(id).map_or_else(String::new, |p| map.nodes[p].name.to_string());
        v.action = Some(undo("Cerré la aplicación y puede volver a crear esta caché"));
        v.detail = format!(
            "Caché de {app}. La aplicación la vuelve a crear sola cuando la necesita; quitarla no borra tu configuración. Cierra {app} antes de moverla, porque podría estar usando estos archivos."
        );
    } else if n.protected || n.has_managed {
        v.detail = "Componente de una aplicación o ubicación administrada. Quitar este elemento puede impedir que un programa funcione.".into();
    } else if n.kept_original {
        v.detail = "Conserva este original. Miga verificó que hay copias con el mismo contenido en esta carpeta.".into();
    } else if let Some(copy) = &n.copy_path {
        if n.copy_verified {
            v.action = Some(undo("Confirmo que puedo eliminar esta copia"));
            v.detail = format!("Miga verificó que esta copia es idéntica al original. Confirma solo si ninguna aplicación necesita la ruta de esta copia.\n\nOriginal: {copy}");
        } else {
            v.detail = format!("Miga no pudo verificar un original idéntico en esta carpeta. Conserva la copia.\n\nOriginal esperado: {copy}");
        }
    } else if let Some(group) = n.group {
        let kept = d.keep.get(&group).copied();
        v.action = Some(match kept {
            Some(k) if k == id => "Cambiar la copia elegida",
            None => "Conservar esta copia",
            Some(_) if safe => "Retirar mi confirmación",
            Some(_) => "Confirmo que esta ruta no se usa",
        });
        let chosen = kept.map_or_else(|| "elige la copia que quieres conservar".to_string(), |k| map.path(k));
        let copies: Vec<String> = map.groups[group as usize].iter().map(|&m| map.path(m)).collect();
        v.detail = format!(
            "Contenido idéntico verificado. Confirma que tus programas no usan la ruta que quieres retirar.\n\nCopia elegida: {chosen}\n\n{}",
            copies.join("\n")
        );
    } else if n.build_root {
        v.action = Some(undo("Puedo recompilar y revisé el contenido"));
        v.detail = "Compilación de Cargo. Confirma que puedes regenerarla y que no guardaste archivos únicos dentro.".into();
    } else if n.installer.is_some() && !n.dir {
        v.action = Some(undo("Confirmo que puedo recuperar el instalador"));
        v.detail = "Confirma que es un instalador que ya usaste y que puedes volver a descargar esta versión o tienes otra copia.".into();
    } else if n.dir && !n.cargo && map.root_id != Some(id) {
        v.action = Some(undo("Confirmo que puedo eliminar toda la carpeta"));
        v.detail = "Confirma solo si revisaste todo el contenido y sabes que ninguna aplicación lo necesita. La carpeta se moverá completa.".into();
        if n.has_protected {
            v.detail.push_str("\n\nContiene DLL u otros componentes que podrían pertenecer a un programa.");
        }
    } else if n.has_review {
        v.detail = "Esta carpeta contiene elementos para revisar. Ábrela para ver los bloques individuales.".into();
    } else if !n.dir && !n.cargo {
        if safe {
            v.action = Some("Retirar mi confirmación");
            v.detail = "Confirmaste que puedes prescindir de este archivo.".into();
        } else {
            v.action = Some("Confirmo que puedo eliminarlo");
            v.detail = if n.library {
                "Windows no muestra esta biblioteca cargada ni dentro de una instalación registrada. Confirma solo si sabes que ninguna aplicación la necesita."
            } else {
                "Miga no reconoce este archivo. Confirma solo si sabes para qué sirve y puedes prescindir de él."
            }
            .into();
        }
    } else {
        v.detail = "Conserva este elemento hasta saber para qué sirve y si alguna aplicación lo necesita.".into();
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_and_reason() {
        let v = Verdict {
            title: "Revisar".into(),
            state: State::Review,
            action: Some("Confirmo que puedo eliminarlo"),
            detail: "Primera frase. Segunda.\n\nMás".into(),
        };
        assert_eq!(v.button(), Some("Marcar para eliminar"));
        assert_eq!(v.hint().as_deref(), Some("Marcar no elimina todavía. Confirmo que puedo eliminarlo."));
        assert_eq!(v.reason(), "Primera frase.");
        let v = Verdict { action: Some("Retirar mi confirmación"), detail: "Sin punto\nresto".into(), ..v };
        assert_eq!((v.button(), v.hint(), v.reason().as_str()), (Some("Quitar de la selección"), None, "Sin punto"));
    }
}
