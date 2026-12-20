pub fn parse(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in src.lines() {
        let line = line.trim();
        if !line.starts_with("[\"") {
            continue;
        }
        let mut fields = Vec::new();
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '"' {
                continue;
            }
            let mut s = String::new();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => {
                        if chars.peek() == Some(&'u') {
                            chars.next();
                            let hex: String = (0..4).filter_map(|_| chars.next()).collect();
                            if let Some(ch) =
                                u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                            {
                                s.push(ch);
                            }
                        }
                    },
                    c => s.push(c),
                }
            }
            fields.push(s);
            if fields.len() == 2 {
                break;
            }
        }
        if fields.len() == 2 {
            let iface = format!("HTML{}Element", fields[1]);
            out.push((fields[0].clone(), iface));
        }
    }
    out
}
