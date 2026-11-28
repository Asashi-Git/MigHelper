//! Favoris Firefox -> arbre de noeuds.
//! Deux sources : la base places.sqlite (lignes moz_bookmarks) ou une sauvegarde *.jsonlz4.

use crate::model::Node;
use std::collections::HashMap;

/// Ligne de moz_bookmarks (jointe a moz_places pour l'URL).
#[derive(Debug, Clone)]
pub struct Row {
    pub id: i64,
    pub parent: i64,
    pub kind: i64, // 1 = lien, 2 = dossier, 3 = separateur
    pub title: String,
    pub url: String,
    pub guid: String,
}

/// Les lignes doivent etre triees par (parent, position).
pub fn from_rows(rows: &[Row]) -> Vec<Node> {
    let mut children: HashMap<i64, Vec<&Row>> = HashMap::new();
    for r in rows { children.entry(r.parent).or_default().push(r); }
    let root = rows.iter().find(|r| r.parent == 0).map(|r| r.id).unwrap_or(1);
    fn emit(children: &HashMap<i64, Vec<&Row>>, parent: i64, depth: usize) -> Vec<Node> {
        let mut out = Vec::new();
        if depth > 64 { return out; }
        for r in children.get(&parent).map(|v| v.as_slice()).unwrap_or(&[]) {
            if r.guid == "tags________" { continue; }
            if r.kind == 2 {
                out.push(Node::Folder { name: r.title.clone(), children: emit(children, r.id, depth + 1) });
            } else if r.kind == 1 && !r.url.is_empty() && !r.url.starts_with("place:") {
                out.push(Node::Url { name: r.title.clone(), url: r.url.clone() });
            }
        }
        out
    }
    emit(&children, root, 0)
}

pub fn count_urls(nodes: &[Node]) -> usize {
    nodes.iter().map(|n| match n {
        Node::Url { .. } => 1,
        Node::Folder { children, .. } => count_urls(children),
    }).sum()
}

fn node(v: &serde_json::Value) -> Option<Node> {
    let title = v.get("title").and_then(|t| t.as_str()).unwrap_or("").to_string();
    match v.get("type").and_then(|t| t.as_str()) {
        Some("text/x-moz-place-container") => {
            if v.get("guid").and_then(|g| g.as_str()) == Some("tags________") { return None; }
            Some(Node::Folder { name: title, children: kids(v) })
        }
        Some("text/x-moz-place") => {
            let uri = v.get("uri").and_then(|u| u.as_str()).unwrap_or("");
            if uri.is_empty() || uri.starts_with("place:") { None } else { Some(Node::Url { name: title, url: uri.to_string() }) }
        }
        _ => None,
    }
}
fn kids(v: &serde_json::Value) -> Vec<Node> {
    v.get("children").and_then(|c| c.as_array()).map(|a| a.iter().filter_map(node).collect()).unwrap_or_default()
}

/// Sauvegarde Firefox (JSON deja decompresse) -> enfants de la racine.
pub fn from_backup_json(json: &str) -> Result<Vec<Node>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(kids(&v))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arbre_depuis_lignes() {
        let r = |id, parent, kind, title: &str, url: &str, guid: &str| Row { id, parent, kind, title: title.into(), url: url.into(), guid: guid.into() };
        let rows = vec![
            r(1, 0, 2, "", "", "root________"),
            r(2, 1, 2, "menu", "", "menu________"),
            r(4, 1, 2, "tags", "", "tags________"),
            r(10, 2, 1, "Site", "https://s.fr", "x"),
            r(11, 2, 1, "Requete", "place:sort=8", "y"),
            r(12, 4, 1, "tag", "https://t.fr", "z"),
        ];
        let t = from_rows(&rows);
        assert_eq!(t, vec![Node::Folder { name: "menu".into(), children: vec![Node::Url { name: "Site".into(), url: "https://s.fr".into() }] }]);
        assert_eq!(count_urls(&t), 1);
    }
    #[test]
    fn arbre_depuis_sauvegarde() {
        let comp = include_bytes!("../tests/fixtures/bookmarks.jsonlz4");
        let json = String::from_utf8(crate::mozlz4::decompress(comp).unwrap()).unwrap();
        let t = from_backup_json(&json).unwrap();
        assert!(count_urls(&t) >= 1, "{:?}", t);
    }
}
