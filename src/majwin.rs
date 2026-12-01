//! Mise a jour cumulative Windows 11 du disque de migration (dossier `Windows 11\Updates`) :
//! lecture du Microsoft Update Catalog, choix de la derniere mise a jour, verification SHA-1.

/// Recherche dans le catalogue (cumulatifs Windows 11 25H2 x64).
pub const URL_RECHERCHE: &str = "https://www.catalog.update.microsoft.com/Search.aspx?q=Cumulative%20Update%20for%20Windows%2011%20Version%2025H2%20for%20x64-based%20Systems";
/// Page qui donne les liens de telechargement d'une mise a jour (POST).
pub const URL_DIALOGUE: &str = "https://www.catalog.update.microsoft.com/DownloadDialog.aspx";

#[derive(Debug, Clone, PartialEq)]
pub struct MajCatalogue {
    pub titre: String,
    /// Identifiant du catalogue (GUID).
    pub id: String,
    /// Numero KB, sans "KB".
    pub kb: String,
    /// Build ("26200.9974" -> (26200, 9974)).
    pub build: (u32, u32),
}

impl MajCatalogue {
    /// Cumulatif "normal" (pas preview, dynamique, .NET, ARM) Windows 11 25H2 x64.
    pub fn est_cumulatif(&self) -> bool {
        let t = self.titre.to_lowercase();
        t.contains("cumulative update for windows 11, version 25h2 for x64-based systems")
            && !t.contains("preview") && !t.contains("dynamic") && !t.contains(".net") && !t.contains("arm64")
    }
}

/// Contenu entre parentheses commencant par `prefixe` (ex. "(KB5132061)" -> "5132061").
fn entre_parentheses<'a>(t: &'a str, prefixe: &str) -> Option<&'a str> {
    let mut reste = t;
    while let Some(i) = reste.find('(') {
        let apres = &reste[i + 1..];
        let j = apres.find(')')?;
        let x = &apres[..j];
        if let Some(v) = x.strip_prefix(prefixe) { return Some(v); }
        reste = &apres[j + 1..];
    }
    None
}

/// Lignes de resultat de la page de recherche du catalogue.
pub fn lire_recherche(html: &str) -> Vec<MajCatalogue> {
    let mut out = Vec::new();
    let mut reste = html;
    while let Some(i) = reste.find("_link'") {
        // id='<guid>_link'
        let avant = &reste[..i];
        let id = avant.rsplit('\'').next().unwrap_or("").to_string();
        let apres = &reste[i..];
        let (Some(a), Some(b)) = (apres.find('>'), apres.find("</a>")) else { break };
        if a < b && id.len() == 36 {
            let titre = apres[a + 1..b].split_whitespace().collect::<Vec<_>>().join(" ");
            let kb = entre_parentheses(&titre, "KB").unwrap_or("").to_string();
            let build = titre.rsplit('(').next().and_then(|x| x.trim_end_matches(')').split_once('.'))
                .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((0, 0));
            out.push(MajCatalogue { titre, id, kb, build });
        }
        reste = &apres[b.max(a) + 1..];
    }
    out
}

/// Dernier cumulatif (build le plus eleve).
pub fn plus_recent(liste: &[MajCatalogue]) -> Option<&MajCatalogue> {
    liste.iter().filter(|m| m.est_cumulatif() && !m.kb.is_empty()).max_by_key(|m| m.build)
}

/// Fichiers de la page de telechargement : (url, nom de fichier).
pub fn lire_dialogue(html: &str) -> Vec<(String, String)> {
    let valeur = |cle: &str, i: usize, j: usize| -> Option<String> {
        let motif = format!("downloadInformation[{i}].files[{j}].{cle} = '");
        let p = html.find(&motif)? + motif.len();
        let q = html[p..].find('\'')?;
        Some(html[p..p + q].to_string())
    };
    let mut out = Vec::new();
    for i in 0..8 {
        for j in 0..16 {
            match (valeur("url", i, j), valeur("fileName", i, j)) {
                (Some(u), Some(n)) => out.push((u, n)),
                _ => break,
            }
        }
    }
    out
}

/// Numero KB d'un nom de fichier "windows11.0-kb5132061-x64_<sha1>.msu".
pub fn kb_du_fichier(nom: &str) -> Option<String> {
    let n = nom.to_lowercase();
    let i = n.find("-kb")? + 3;
    let kb: String = n[i..].chars().take_while(|c| c.is_ascii_digit()).collect();
    (!kb.is_empty()).then_some(kb)
}

/// Empreinte SHA-1 (hexadecimal) contenue dans le nom de fichier Microsoft.
pub fn sha1_du_nom(nom: &str) -> Option<String> {
    let n = nom.to_lowercase();
    let base = n.strip_suffix(".msu").or_else(|| n.strip_suffix(".cab"))?;
    let h = base.rsplit('_').next()?;
    (h.len() == 40 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| h.to_string())
}

/// Encodage "x-www-form-urlencoded".
pub fn encoder_url(s: &str) -> String {
    s.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}

/// Corps de la requete POST de la page de telechargement pour la mise a jour `id`.
pub fn corps_dialogue(id: &str) -> String {
    let json = format!("[{{\"size\":0,\"languages\":\"\",\"uidInfo\":\"{id}\",\"updateID\":\"{id}\"}}]");
    format!("updateIDs={}&updateIDsBlockedForImport=&wsusApiPresent=&contentImport=&sku=&serverName=&ssl=&portNumber=&version=", encoder_url(&json))
}

/// SHA-1 (FIPS 180-4), calcul par morceaux (fichiers de plusieurs Go).
pub struct Sha1 { h: [u32; 5], bloc: Vec<u8>, total: u64 }

impl Default for Sha1 { fn default() -> Self { Self::new() } }

impl Sha1 {
    pub fn new() -> Self { Sha1 { h: [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0], bloc: Vec::with_capacity(64), total: 0 } }

    fn compresser(h: &mut [u32; 5], b: &[u8]) {
        let mut w = [0u32; 80];
        for i in 0..16 { w[i] = u32::from_be_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]); }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1); }
        let (mut a, mut bb, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((bb & c) | (!bb & d), 0x5A827999),
                20..=39 => (bb ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((bb & c) | (bb & d) | (c & d), 0x8F1BBCDC),
                _ => (bb ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d; d = c; c = bb.rotate_left(30); bb = a; a = t;
        }
        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(bb); h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d); h[4] = h[4].wrapping_add(e);
    }

    pub fn ajouter(&mut self, mut data: &[u8]) {
        self.total += data.len() as u64;
        if !self.bloc.is_empty() {
            let n = (64 - self.bloc.len()).min(data.len());
            self.bloc.extend_from_slice(&data[..n]);
            data = &data[n..];
            if self.bloc.len() == 64 { let b = std::mem::take(&mut self.bloc); Self::compresser(&mut self.h, &b); self.bloc = b; self.bloc.clear(); }
        }
        while data.len() >= 64 { Self::compresser(&mut self.h, &data[..64]); data = &data[64..]; }
        self.bloc.extend_from_slice(data);
    }

    /// Empreinte en hexadecimal minuscule.
    pub fn finir(mut self) -> String {
        let bits = self.total.wrapping_mul(8);
        let mut fin = std::mem::take(&mut self.bloc);
        fin.push(0x80);
        while fin.len() % 64 != 56 { fin.push(0); }
        fin.extend_from_slice(&bits.to_be_bytes());
        for b in fin.chunks(64) { Self::compresser(&mut self.h, b); }
        self.h.iter().map(|x| format!("{x:08x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECHERCHE: &str = r#"
        <a id='667b24e6-c2ef-419d-8b8d-41107ca1bf0c_link' href= "javascript:void(0);" onclick='goToDetails("667b24e6-c2ef-419d-8b8d-41107ca1bf0c");' class="x">
            2026-11 Setup Dynamic Update for Windows 11, version 25H2 for x64-based Systems (KB5135609)
        </a>
        <a id='11111111-2222-3333-4444-555555555555_link' href= "javascript:void(0);" class="x">
            2026-11 Cumulative Update Preview for Windows 11, version 25H2 for x64-based Systems (KB5132057) (26200.10075)
        </a>
        <a id='950b2422-28ad-4493-a96c-03725fd0d8c2_link' href= "javascript:void(0);" class="x">
            2026-11 Cumulative Update for Windows 11, version 25H2 for x64-based Systems (KB5132061) (26200.9974)
        </a>
        <a id='aaaaaaaa-2222-3333-4444-555555555555_link' href= "javascript:void(0);" class="x">
            2026-10 Cumulative Update for Windows 11, version 25H2 for x64-based Systems (KB5134133) (26200.9725)
        </a>
        <a id='bbbbbbbb-2222-3333-4444-555555555555_link' href= "javascript:void(0);" class="x">
            2026-08 Cumulative Update Preview for Windows 11, version 25H2 for x64-based Systems (KB5120998) (26200.9278)
        </a>"#;

    #[test]
    fn recherche() {
        let l = lire_recherche(RECHERCHE);
        assert_eq!(l.len(), 5);
        assert_eq!(l[2].id, "950b2422-28ad-4493-a96c-03725fd0d8c2");
        assert_eq!(l[2].kb, "5132061");
        assert_eq!(l[2].build, (26200, 9974));
        assert_eq!(l[0].build, (0, 0));
        assert!(!l[0].est_cumulatif() && !l[1].est_cumulatif() && l[2].est_cumulatif());
        // la preview de build plus eleve n'est pas retenue
        assert_eq!(plus_recent(&l).map(|m| m.kb.as_str()), Some("5132061"));
        assert_eq!(l.iter().find(|m| m.kb == "5120998").map(|m| m.build), Some((26200, 9278)));
    }

    #[test]
    fn dialogue() {
        let h = "downloadInformation[0].files[0].url = 'https://x/windows11.0-kb5132061-x64_aedc878e9e078df2ec7e2cfb98dd5b21831cdbcc.msu';\n\
                 downloadInformation[0].files[0].fileName = 'windows11.0-kb5132061-x64_aedc878e9e078df2ec7e2cfb98dd5b21831cdbcc.msu';\n\
                 downloadInformation[0].files[1].url = 'https://x/windows11.0-kb5043080-x64_953449672073f8fb99badb4cc6d5d7849b9c83e8.msu';\n\
                 downloadInformation[0].files[1].fileName = 'windows11.0-kb5043080-x64_953449672073f8fb99badb4cc6d5d7849b9c83e8.msu';";
        let f = lire_dialogue(h);
        assert_eq!(f.len(), 2);
        assert_eq!(kb_du_fichier(&f[0].1).as_deref(), Some("5132061"));
        assert_eq!(kb_du_fichier(&f[1].1).as_deref(), Some("5043080"));
        assert_eq!(sha1_du_nom(&f[0].1).as_deref(), Some("aedc878e9e078df2ec7e2cfb98dd5b21831cdbcc"));
        assert_eq!(sha1_du_nom("autre.msu"), None);
        assert!(corps_dialogue("abc").starts_with("updateIDs=%5B%7B%22size%22%3A0"));
    }

    #[test]
    fn sha1() {
        let h = |s: &[u8]| { let mut x = Sha1::new(); x.ajouter(s); x.finir() };
        assert_eq!(h(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(h(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(h(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
        // decoupage arbitraire = meme resultat
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
        let mut x = Sha1::new();
        for c in data.chunks(37) { x.ajouter(c); }
        assert_eq!(x.finir(), h(&data));
    }
}
