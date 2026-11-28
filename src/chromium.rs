//! Fichier "Bookmarks" Chromium (Chrome/Edge/Brave/...) : construction du JSON
//! avec le checksum MD5 attendu par le navigateur (sinon Chrome rejette le fichier).
//! Algorithme : pour chaque noeud, id (ASCII) + titre (UTF-16LE) + "folder" | "url"+url (UTF-8),
//! parcours bookmark_bar -> other -> synced, dossier avant ses enfants.

use crate::md5min::Md5;
use crate::model::Node;

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
}
fn ck_folder(ctx: &mut Md5, id: u64, title: &str) {
    ctx.consume(id.to_string().as_bytes());
    ctx.consume(&utf16le(title));
    ctx.consume(b"folder");
}
fn ck_url(ctx: &mut Md5, id: u64, title: &str, url: &str) {
    ctx.consume(id.to_string().as_bytes());
    ctx.consume(&utf16le(title));
    ctx.consume(b"url");
    ctx.consume(url.as_bytes());
}
fn json_esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}
fn node_json(ctx: &mut Md5, next: &mut u64, node: &Node, date: &str) -> String {
    *next += 1;
    let id = *next;
    match node {
        Node::Folder { name, children } => {
            ck_folder(ctx, id, name);
            let kids: Vec<String> = children.iter().map(|c| node_json(ctx, next, c, date)).collect();
            format!(
                r#"{{"date_added":"{date}","id":"{id}","name":"{}","type":"folder","children":[{}]}}"#,
                json_esc(name), kids.join(",")
            )
        }
        Node::Url { name, url } => {
            ck_url(ctx, id, name, url);
            format!(
                r#"{{"date_added":"{date}","id":"{id}","name":"{}","type":"url","url":"{}"}}"#,
                json_esc(name), json_esc(url)
            )
        }
    }
}

/// Construit le contenu complet d'un fichier Bookmarks Chromium (chaine JSON, UTF-8 sans BOM).
pub fn build_bookmarks(children: &[Node], date: &str) -> String {
    let mut ctx = Md5::new();
    let mut next = 3u64; // ids 1/2/3 = dossiers racine ; enfants a partir de 4
    ck_folder(&mut ctx, 1, "Bookmarks bar");
    let bar: Vec<String> = children.iter().map(|c| node_json(&mut ctx, &mut next, c, date)).collect();
    ck_folder(&mut ctx, 2, "Other bookmarks");
    ck_folder(&mut ctx, 3, "Mobile bookmarks");
    let checksum = ctx.hex();
    format!(
        r#"{{"checksum":"{checksum}","roots":{{"bookmark_bar":{{"date_added":"{date}","id":"1","name":"Bookmarks bar","type":"folder","children":[{}]}},"other":{{"date_added":"{date}","id":"2","name":"Other bookmarks","type":"folder","children":[]}},"synced":{{"date_added":"{date}","id":"3","name":"Mobile bookmarks","type":"folder","children":[]}}}},"version":1}}"#,
        bar.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::build_bookmarks;
    use crate::model::Node;
    #[test]
    fn checksum_conforme_chromium() {
        let children = vec![
            Node::Folder { name: "Dossier é&<".into(), children: vec![
                Node::Url { name: "Lien A".into(), url: "https://a.fr/?x=1&y=2".into() },
            ] },
            Node::Url { name: "Lien B".into(), url: "http://b.local".into() },
        ];
        let json = build_bookmarks(&children, "0");
        // valeur de reference calculee independamment (Python) et acceptee par Chromium
        assert!(json.contains("\"checksum\":\"33183126d8c172aab3210f2a018394bb\""),
            "checksum inattendu dans: {}", json);
    }
}
