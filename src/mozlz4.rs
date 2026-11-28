//! Decompression des sauvegardes de favoris Firefox (*.jsonlz4, format mozLz4).
//! En-tete "mozLz40\0" + taille u32 LE + bloc LZ4 brut.

pub fn decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 12 || &data[0..8] != b"mozLz40\0" {
        return Err("format mozLz4 inattendu".into());
    }
    let size = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
    lz4_block(&data[12..], size)
}

fn lz4_block(src: &[u8], dest_size: usize) -> Result<Vec<u8>, String> {
    let mut dst = vec![0u8; dest_size];
    let mut s = 0usize;
    let mut d = 0usize;
    let get = |sl: &[u8], i: usize| -> Result<u8, String> {
        sl.get(i).copied().ok_or_else(|| "bloc LZ4 tronque".to_string())
    };
    while s < src.len() && d < dest_size {
        let token = src[s]; s += 1;
        // literals
        let mut lit = (token >> 4) as usize;
        if lit == 15 {
            loop {
                let b = get(src, s)?; s += 1; lit += b as usize;
                if b != 255 { break; }
            }
        }
        for _ in 0..lit {
            if d >= dest_size { break; }
            dst[d] = get(src, s)?; d += 1; s += 1;
        }
        if s >= src.len() { break; }
        // match
        let offset = (get(src, s)? as usize) | ((get(src, s + 1)? as usize) << 8); s += 2;
        if offset == 0 || offset > d { return Err("offset LZ4 invalide".into()); }
        let mut mlen = (token & 0x0F) as usize;
        if mlen == 15 {
            loop {
                let b = get(src, s)?; s += 1; mlen += b as usize;
                if b != 255 { break; }
            }
        }
        mlen += 4;
        let mut mpos = d - offset;
        for _ in 0..mlen {
            if d >= dest_size { break; }
            dst[d] = dst[mpos]; d += 1; mpos += 1;
        }
    }
    Ok(dst)
}

#[cfg(test)]
mod tests {
    #[test]
    fn decompresse_fixture_firefox() {
        let comp = include_bytes!("../tests/fixtures/bookmarks.jsonlz4");
        let expected = include_bytes!("../tests/fixtures/bookmarks.json");
        let out = super::decompress(comp).expect("decompression");
        assert_eq!(out, expected);
    }
    #[test]
    fn rejette_mauvais_entete() {
        assert!(super::decompress(b"pasbon").is_err());
    }
}
