/// Un noeud de favori : dossier (avec enfants) ou lien.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Folder { name: String, children: Vec<Node> },
    Url { name: String, url: String },
}
