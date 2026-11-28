//! Favoris au format HTML Netscape : generation (depuis un arbre) et lecture (vers un arbre).

use crate::model::Node;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
fn unesc(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

fn emit(out: &mut String, node: &Node, depth: usize) {
    let ind = "    ".repeat(depth);
    match node {
        Node::Folder { name, children } => {
            out.push_str(&format!("{ind}<DT><H3>{}</H3>\n", esc(name)));
            out.push_str(&format!("{ind}<DL><p>\n"));
            for c in children { emit(out, c, depth + 1); }
            out.push_str(&format!("{ind}</DL><p>\n"));
        }
        Node::Url { name, url } => {
            out.push_str(&format!("{ind}<DT><A HREF=\"{}\">{}</A>\n", esc(url), esc(name)));
        }
    }
}

/// Genere un fichier HTML Netscape importable par n'importe quel navigateur.
pub fn to_html(children: &[Node]) -> String {
    let mut out = String::new();
    out.push_str("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n");
    out.push_str("<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n");
    out.push_str("<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n");
    for c in children { emit(&mut out, c, 1); }
    out.push_str("</DL><p>\n");
    out
}

fn between(line: &str, open_tag: &str, close_tag: &str) -> Option<String> {
    let start_tag = line.find(open_tag)?;
    let gt = line[start_tag..].find('>')? + start_tag + 1;
    let end = line.find(close_tag)?;
    if end >= gt { Some(line[gt..end].to_string()) } else { None }
}
fn href(line: &str) -> Option<String> {
    let a = line.find("<A ")?;
    let i = line[a..].find("HREF=\"")? + a + 6;
    let rest = &line[i..];
    let j = rest.find('"')?;
    Some(rest[..j].to_string())
}

/// Lit un fichier HTML Netscape et renvoie les noeuds de premier niveau.
pub fn parse_html(html: &str) -> Vec<Node> {
    struct Frame { name: Option<String>, children: Vec<Node> }
    let mut stack: Vec<Frame> = vec![Frame { name: None, children: Vec::new() }];
    for raw in html.lines() {
        let t = raw.trim();
        if t.starts_with("<DT><A ") {
            if let (Some(h), Some(txt)) = (href(t), between(t, "<A ", "</A>")) {
                stack.last_mut().unwrap().children.push(Node::Url { name: unesc(&txt), url: unesc(&h) });
            }
        } else if t.starts_with("<DT><H3") {
            if let Some(name) = between(t, "<H3", "</H3>") {
                stack.push(Frame { name: Some(unesc(&name)), children: Vec::new() });
            }
        } else if t.starts_with("</DL>") {
            if stack.len() > 1 {
                let f = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(Node::Folder { name: f.name.unwrap_or_default(), children: f.children });
            }
        }
    }
    while stack.len() > 1 {
        let f = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(Node::Folder { name: f.name.unwrap_or_default(), children: f.children });
    }
    stack.pop().unwrap().children
}

#[cfg(test)]
mod tests {
    use super::{to_html, parse_html};
    use crate::model::Node;
    #[test]
    fn aller_retour() {
        let tree = vec![
            Node::Url { name: "Google & Co".into(), url: "https://g.com/?a=1&b=2".into() },
            Node::Folder { name: "Dossier <RH>".into(), children: vec![
                Node::Url { name: "Intranet \"x\"".into(), url: "http://intra.local".into() },
            ] },
        ];
        let html = to_html(&tree);
        let back = parse_html(&html);
        assert_eq!(back, tree);
    }
}
