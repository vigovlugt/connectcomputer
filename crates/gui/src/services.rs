use gpui_kit::assets::IconName;

pub struct Service {
    pub name: &'static str,
    pub port: u16,
    pub aliases: &'static [&'static str],
    pub icon: ServiceIcon,
}

#[derive(Clone, Copy)]
pub enum ServiceIcon {
    Image(&'static str, &'static [u8]),
    Symbol(IconName),
}

macro_rules! image {
    ($file:literal) => {
        ServiceIcon::Image(
            concat!("services/", $file),
            include_bytes!(concat!("../assets/services/", $file)),
        )
    };
}

const SERVICES: &[Service] = &[
    Service {
        name: "SSH",
        port: 22,
        aliases: &["sftp", "shell", "terminal", "git"],
        icon: image!("terminal.png"),
    },
    Service {
        name: "HTTP",
        port: 80,
        aliases: &["web", "website", "nginx", "apache", "caddy"],
        icon: ServiceIcon::Symbol(IconName::Globe),
    },
    Service {
        name: "HTTPS",
        port: 443,
        aliases: &["web", "website", "tls", "ssl"],
        icon: ServiceIcon::Symbol(IconName::Lock),
    },
    Service {
        name: "SMB",
        port: 445,
        aliases: &["samba", "file sharing", "windows share", "cifs"],
        icon: ServiceIcon::Symbol(IconName::FolderOpen),
    },
    Service {
        name: "Web app",
        port: 3000,
        aliases: &["node", "next.js", "react", "express", "rails", "grafana"],
        icon: image!("nodejs.png"),
    },
    Service {
        name: "MySQL",
        port: 3306,
        aliases: &["mariadb", "database", "sql"],
        icon: image!("mysql.png"),
    },
    Service {
        name: "Remote Desktop",
        port: 3389,
        aliases: &["rdp", "windows", "remote"],
        icon: image!("microsoft-remote-desktop.png"),
    },
    Service {
        name: "Angular",
        port: 4200,
        aliases: &["ng"],
        icon: image!("angular.png"),
    },
    Service {
        name: "Flask",
        port: 5000,
        aliases: &["python"],
        icon: image!("flask.png"),
    },
    Service {
        name: "Vite",
        port: 5173,
        aliases: &["svelte", "vue", "react"],
        icon: image!("vite.png"),
    },
    Service {
        name: "PostgreSQL",
        port: 5432,
        aliases: &["postgres", "database", "sql"],
        icon: image!("postgresql.png"),
    },
    Service {
        name: "VNC",
        port: 5900,
        aliases: &["screen sharing", "remote", "desktop"],
        icon: image!("novnc.png"),
    },
    Service {
        name: "Redis",
        port: 6379,
        aliases: &["valkey", "cache"],
        icon: image!("redis.png"),
    },
    Service {
        name: "Terraria",
        port: 7777,
        aliases: &["game"],
        icon: image!("terraria.png"),
    },
    Service {
        name: "Python server",
        port: 8000,
        aliases: &["http.server", "django", "fastapi", "uvicorn"],
        icon: image!("python.png"),
    },
    Service {
        name: "HTTP alternate",
        port: 8080,
        aliases: &["web", "proxy", "jenkins", "tomcat"],
        icon: ServiceIcon::Symbol(IconName::Globe),
    },
    Service {
        name: "Jellyfin",
        port: 8096,
        aliases: &["media", "movies", "tv"],
        icon: image!("jellyfin.png"),
    },
    Service {
        name: "Home Assistant",
        port: 8123,
        aliases: &["hass", "smart home"],
        icon: image!("home-assistant.png"),
    },
    Service {
        name: "Syncthing",
        port: 8384,
        aliases: &["sync"],
        icon: image!("syncthing.png"),
    },
    Service {
        name: "Jupyter",
        port: 8888,
        aliases: &["notebook", "python"],
        icon: image!("jupyter.png"),
    },
    Service {
        name: "Cockpit",
        port: 9090,
        aliases: &["prometheus", "admin"],
        icon: image!("cockpit-light.png"),
    },
    Service {
        name: "Elasticsearch",
        port: 9200,
        aliases: &["opensearch", "search"],
        icon: image!("elasticsearch.png"),
    },
    Service {
        name: "Ollama",
        port: 11434,
        aliases: &["llm", "ai"],
        icon: image!("ollama-dark.png"),
    },
    Service {
        name: "Minecraft",
        port: 25565,
        aliases: &["mc", "java", "game"],
        icon: image!("minecraft.png"),
    },
    Service {
        name: "MongoDB",
        port: 27017,
        aliases: &["mongo", "database"],
        icon: image!("mongodb.png"),
    },
    Service {
        name: "Plex",
        port: 32400,
        aliases: &["media", "movies", "tv"],
        icon: image!("plex.png"),
    },
];

pub fn find(port: u16) -> Option<&'static Service> {
    SERVICES.iter().find(|service| service.port == port)
}

pub fn image(path: &str) -> Option<&'static [u8]> {
    SERVICES.iter().find_map(|service| match service.icon {
        ServiceIcon::Image(image_path, bytes) if image_path == path => Some(bytes),
        _ => None,
    })
}

pub fn search(query: &str) -> Vec<&'static Service> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return SERVICES.iter().collect();
    }

    let mut matches: Vec<(u8, &'static Service)> = SERVICES
        .iter()
        .filter_map(|service| rank(service, &query).map(|rank| (rank, service)))
        .collect();
    matches.sort_by_key(|(rank, service)| (*rank, service.port));
    matches.into_iter().map(|(_, service)| service).collect()
}

fn rank(service: &Service, query: &str) -> Option<u8> {
    let name = service.name.to_lowercase();
    let aliases = || service.aliases.iter();
    if name.starts_with(query) {
        Some(0)
    } else if aliases().any(|alias| alias.starts_with(query)) {
        Some(1)
    } else if service.port.to_string().starts_with(query) {
        Some(2)
    } else if name.contains(query) {
        Some(3)
    } else if aliases().any(|alias| alias.contains(query)) {
        Some(4)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ports(query: &str) -> Vec<u16> {
        search(query)
            .into_iter()
            .map(|service| service.port)
            .collect()
    }

    #[test]
    fn matches_name_prefix() {
        assert_eq!(ports("mine"), vec![25565]);
    }

    #[test]
    fn matches_alias() {
        assert_eq!(ports("rdp"), vec![3389]);
        assert_eq!(ports("postgres"), vec![5432]);
    }

    #[test]
    fn is_case_insensitive() {
        assert_eq!(ports("  SSH "), vec![22]);
    }

    #[test]
    fn ranks_name_before_alias() {
        assert_eq!(ports("python")[0], 8000);
    }

    #[test]
    fn matches_port_prefix() {
        assert_eq!(ports("2556"), vec![25565]);
    }

    #[test]
    fn empty_query_lists_everything() {
        assert_eq!(ports(" ").len(), SERVICES.len());
    }

    #[test]
    fn images_resolve() {
        for service in SERVICES {
            if let ServiceIcon::Image(path, bytes) = service.icon {
                assert_eq!(image(path), Some(bytes));
            }
        }
    }

    #[test]
    fn unique_ports() {
        let mut seen = std::collections::HashSet::new();
        assert!(SERVICES.iter().all(|service| seen.insert(service.port)));
    }
}
