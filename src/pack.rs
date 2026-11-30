//! Paquet de fichiers integre a l'exe (drivers d'imprimantes).
//! Format : "MHPK1" puis, pour chaque fichier : longueur du chemin (u16), chemin UTF-8 ('/'),
//! taille d'origine (u64), longueur des donnees (u64), donnees (compressees par l'appelant).
//! Partage par build.rs (ecriture) et l'application (lecture) : aucune dependance.

const MAGIC: &[u8; 5] = b"MHPK1";

pub struct Entree<'a> {
    pub chemin: String,
    pub taille: u64,
    pub donnees: &'a [u8],
}

pub fn ecrire(fichiers: &[(String, u64, Vec<u8>)]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    for (chemin, taille, donnees) in fichiers {
        let c = chemin.as_bytes();
        out.extend_from_slice(&(c.len() as u16).to_le_bytes());
        out.extend_from_slice(c);
        out.extend_from_slice(&taille.to_le_bytes());
        out.extend_from_slice(&(donnees.len() as u64).to_le_bytes());
        out.extend_from_slice(donnees);
    }
    out
}

pub fn lire(pack: &[u8]) -> Result<Vec<Entree<'_>>, String> {
    if pack.is_empty() { return Ok(Vec::new()); }
    if pack.len() < MAGIC.len() || &pack[..MAGIC.len()] != MAGIC { return Err("paquet de drivers invalide".into()); }
    let mut i = MAGIC.len();
    let mut out = Vec::new();
    let lire_u64 = |p: &[u8], i: usize| -> Option<u64> { p.get(i..i + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap())) };
    while i < pack.len() {
        let n = pack.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or("paquet tronque")?;
        i += 2;
        let chemin = std::str::from_utf8(pack.get(i..i + n).ok_or("paquet tronque")?).map_err(|_| "chemin invalide")?.to_string();
        i += n;
        let taille = lire_u64(pack, i).ok_or("paquet tronque")?;
        let len = lire_u64(pack, i + 8).ok_or("paquet tronque")? as usize;
        i += 16;
        let donnees = pack.get(i..i + len).ok_or("paquet tronque")?;
        i += len;
        out.push(Entree { chemin, taille, donnees });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aller_retour() {
        let p = ecrire(&[("Sharp/a.inf".into(), 3, b"abc".to_vec()), ("Sharp/x/b.dll".into(), 0, Vec::new())]);
        let e = lire(&p).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].chemin, "Sharp/a.inf");
        assert_eq!(e[0].donnees, b"abc");
        assert_eq!(e[1].chemin, "Sharp/x/b.dll");
        assert!(lire(&[]).unwrap().is_empty());
        assert!(lire(b"XXXX").is_err());
        assert!(lire(&p[..p.len() - 1]).is_err());
    }
}
