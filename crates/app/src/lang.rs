use faxina_core::{Group, Risk, Text};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Lang {
    Pt,
    En,
}

impl Lang {
    pub fn from_system(tags: &[String]) -> Self {
        if tags
            .first()
            .is_some_and(|t| t.to_ascii_lowercase().starts_with("pt"))
        {
            Self::Pt
        } else {
            Self::En
        }
    }
    pub fn t(self, pt: &'static str, en: &'static str) -> &'static str {
        if self == Self::Pt { pt } else { en }
    }
    pub fn text(self, t: &Text) -> &str {
        if self == Self::Pt { &t.pt } else { &t.en }
    }

    /// Base 1024 com o rótulo "GB", igual ao Explorer do Windows.
    pub fn size(self, bytes: u64) -> String {
        let (mut v, mut u) = (bytes as f64, 0);
        while v >= 1023.95 && u < 4 {
            v /= 1024.0;
            u += 1;
        }
        let unit = ["B", "KB", "MB", "GB", "TB"][u];
        let s = if u >= 3 || (u == 2 && v < 10.0) {
            format!("{v:.1} {unit}")
        } else {
            format!("{v:.0} {unit}")
        };
        if self == Self::Pt {
            s.replace('.', ",")
        } else {
            s
        }
    }
    pub fn count(self, n: u64) -> String {
        let d = n.to_string();
        let mut out = String::new();
        for (i, c) in d.chars().enumerate() {
            if i > 0 && (d.len() - i).is_multiple_of(3) {
                out.push(if self == Self::Pt { '.' } else { ',' });
            }
            out.push(c);
        }
        out
    }
    pub fn items(self, n: usize) -> String {
        match (self, n) {
            (Self::Pt, 1) => "1 item".into(),
            (Self::Pt, _) => format!("{n} itens"),
            (_, 1) => "1 item".into(),
            _ => format!("{n} items"),
        }
    }
    pub fn group(self, g: Group) -> &'static str {
        match g {
            Group::System => self.t("Windows", "Windows"),
            Group::Packages => self.t("Gerenciadores de pacotes", "Package managers"),
            Group::Projects => self.t("Projetos parados", "Idle projects"),
            Group::Editors => self.t("Editores de código", "Code editors"),
            Group::Browsers => self.t("Navegadores e apps", "Browsers and apps"),
            Group::Containers => self.t("Docker", "Docker"),
            Group::Ai => self.t("Inteligência artificial", "AI tools"),
            Group::Mobile => self.t("Android", "Android"),
        }
    }
    pub fn risk(self, r: Risk) -> &'static str {
        match r {
            Risk::Safe => self.t("Seguro", "Safe"),
            Risk::Rebuild => self.t("Dá trabalho refazer", "Takes work to redo"),
            Risk::Loss => self.t("Perde dados", "Loses data"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes_and_counts() {
        assert_eq!(Lang::Pt.size(0), "0 B");
        assert_eq!(Lang::Pt.size(29_420_000_000), "27,4 GB");
        assert_eq!(Lang::En.size(1023 * 1024 * 1024 + 1024 * 1000), "1.0 GB"); // arredonda para a unidade de cima
        assert_eq!(Lang::En.size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(Lang::Pt.count(8_123_456), "8.123.456");
        assert_eq!(Lang::En.count(999), "999");
    }
    #[test]
    fn system_language() {
        assert_eq!(
            Lang::from_system(&["pt-BR".into(), "en-US".into()]),
            Lang::Pt
        );
        assert_eq!(Lang::from_system(&["de-DE".into()]), Lang::En);
        assert_eq!(Lang::from_system(&[]), Lang::En);
    }
}
