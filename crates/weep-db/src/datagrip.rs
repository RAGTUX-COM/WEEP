//! DataGrip's data sources read as WEEP's connections (the revisit's step
//! 12): a project's `.idea/dataSources.xml` with its per-user twin
//! `.idea/dataSources.local.xml`, and the XML DataGrip puts on the
//! clipboard when a data source is copied. The format is DataGrip's own,
//! read for its behaviour (the probe's `live.md`, "Files written"); the
//! fixtures in the tests are WEEP's own.
//!
//! - **By driver id**: a data source's `driver-ref` is DataGrip's driver
//!   id, the name WEEP's drivers took (decision 9); a variant of a driver
//!   (`sqlite.xerial`, `postgresql.aws_wrapper`) is read as the driver
//!   before its first dot. A data source of a driver WEEP lacks is left
//!   out, and said.
//! - **No password**: none is read, from any element or from the URL; one
//!   found in a URL is cut out and counted, so the app can say so.
//! - **The URL becomes the fields** where they say all of it (a file, or a
//!   host, port and database with no parameters); otherwise it is kept as
//!   the connection's `url`. `$PROJECT_DIR$` and `$USER_HOME$` are DataGrip's
//!   macros, resolved; a file inside the workspace is kept relative to it.
//! - The data source's `uuid` is the connection's id, so a second import of
//!   the same file adds nothing (`form::add_all`).
//! - Read from the per-user part: the user's name, no authentication
//!   (`no-auth`) or `~/.pgpass` (`pgpass`). The schema choice, the server's
//!   version and the secret's storage are not taken.
//! - **Encryption and the tunnel**: a URL's `sslmode` and its kin become the
//!   connection's `ssl` (so a URL left with no other parameter becomes the
//!   fields), and `<ssl-config>` (its CA, client certificate and key files
//!   and its mode) and an `<ssh-properties>` that names its host, port, user,
//!   authentication and key file are read where a data source has them. An
//!   SSH configuration DataGrip keeps in its own folder (`ssh-config-id`
//!   alone) is not in the project: it is said in [`Imported::notes`]. These
//!   elements' names are DataGrip's as WEEP's lane knew them, not checked
//!   against a file DataGrip wrote (none was on the machine).

use crate::connections::{
    resolve_path, ssl_of_params, store_path, Auth, Connection, Driver, Local, Ssh, SshAuth,
    SslMode, Transactions, MEMORY,
};
use crate::url;
use std::collections::HashMap;
use std::path::Path;

/// What a read of DataGrip's data sources gave.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imported {
    /// The connections and the user's part of each, in the file's order.
    pub rows: Vec<(Connection, Local)>,
    /// The data sources left out: the name and why.
    pub skipped: Vec<(String, String)>,
    /// The passwords found (in a URL) and left out.
    pub passwords: usize,
    /// The data sources taken with something left out: the name and what.
    pub notes: Vec<(String, String)>,
}

/// The WEEP driver of a DataGrip driver id: the id itself, else the part
/// before its first dot (`sqlite.xerial` is SQLite's).
pub fn driver_of(driver_ref: &str) -> Driver {
    let id = driver_ref.trim();
    let whole = Driver::from(id.to_string());
    if whole.is_supported() {
        return whole;
    }
    let head = id.split('.').next().unwrap_or(id);
    let head = Driver::from(head.to_string());
    if head.is_supported() {
        head
    } else {
        whole
    }
}

/// The two files of a project: `folder` is the project (holding `.idea`)
/// or its `.idea` itself. `root` is the workspace the connections go to.
pub fn read_folder(folder: &Path, root: &Path) -> Result<Imported, String> {
    let (idea, project) = if folder.join("dataSources.xml").is_file() {
        (
            folder.to_path_buf(),
            folder.parent().unwrap_or(folder).to_path_buf(),
        )
    } else {
        (folder.join(".idea"), folder.to_path_buf())
    };
    let shared_path = idea.join("dataSources.xml");
    let shared = std::fs::read_to_string(&shared_path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            format!("{} has no .idea/dataSources.xml", folder.display())
        }
        _ => format!("{}: {e}", shared_path.display()),
    })?;
    let local = std::fs::read_to_string(idea.join("dataSources.local.xml")).ok();
    parse(&shared, local.as_deref(), &project, root)
}

/// One `<data-source>`'s children by their element's name, the text of
/// each (an attribute of `auth-provider` and the like is not needed); a
/// child's own children as `parent/child` (`ssl-config/ca-cert`).
type Children = HashMap<String, String>;

/// The XML of DataGrip's data sources: a whole `dataSources.xml`, or what
/// it puts on the clipboard (`#` lines before one or more `<data-source>`
/// elements). `local` is the per-user file, matched by `uuid`, else name.
/// `project` is DataGrip's `$PROJECT_DIR$`.
pub fn parse(
    shared: &str,
    local: Option<&str>,
    project: &Path,
    root: &Path,
) -> Result<Imported, String> {
    let sources = data_sources(shared)?;
    if sources.is_empty() {
        return Err("no data source was found in DataGrip's XML".to_string());
    }
    let mut locals: Vec<(String, String, Children)> = Vec::new();
    if let Some(local) = local {
        // A per-user file that does not parse gives nothing of its own.
        locals = data_sources(local).unwrap_or_default();
    }
    let mut out = Imported::default();
    for (name, uuid, mut children) in sources {
        if let Some((_, _, own)) = locals
            .iter()
            .find(|(n, u, _)| (!uuid.is_empty() && *u == uuid) || (uuid.is_empty() && *n == name))
        {
            for (key, value) in own {
                children.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
        match source(&name, &uuid, &children, project, root) {
            Ok((connection, local, password)) => {
                out.passwords += usize::from(password);
                if connection.ssh.is_none()
                    && children
                        .get("ssh-properties/enabled")
                        .is_some_and(|v| v == "true")
                {
                    out.notes.push((
                        name.clone(),
                        "its SSH tunnel is a configuration of DataGrip's own folder, not \
                         imported"
                            .to_string(),
                    ));
                }
                out.rows.push((connection, local));
            }
            Err(why) => out.skipped.push((name, why)),
        }
    }
    Ok(out)
}

/// Every `<data-source>` element: its name, uuid and children.
fn data_sources(text: &str) -> Result<Vec<(String, String, Children)>, String> {
    // The clipboard's form: `#` lines, then the elements with no root.
    let body: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let body = strip_declaration(&body);
    let wrapped = format!("<weep-import>{body}</weep-import>");
    let document = roxmltree::Document::parse(&wrapped)
        .map_err(|e| format!("DataGrip's XML does not parse: {e}"))?;
    let mut out = Vec::new();
    for node in document
        .descendants()
        .filter(|n| n.has_tag_name("data-source"))
    {
        let mut children = Children::new();
        for child in node.children().filter(|c| c.is_element()) {
            let tag = child.tag_name().name().to_string();
            let text = child.text().unwrap_or_default().trim().to_string();
            for inner in child.children().filter(|c| c.is_element()) {
                let text = inner.text().unwrap_or_default().trim().to_string();
                children
                    .entry(format!("{tag}/{}", inner.tag_name().name()))
                    .or_insert(text);
            }
            children.entry(tag).or_insert(text);
        }
        out.push((
            node.attribute("name").unwrap_or_default().to_string(),
            node.attribute("uuid").unwrap_or_default().to_string(),
            children,
        ));
    }
    Ok(out)
}

/// The text without an XML declaration (`<?xml ...?>`), which may only
/// come first and the wrapping would put second.
fn strip_declaration(text: &str) -> String {
    let mut out = text.to_string();
    while let Some(start) = out.find("<?xml") {
        match out[start..].find("?>") {
            Some(end) => out.replace_range(start..start + end + 2, ""),
            None => break,
        }
    }
    out
}

/// DataGrip's macros in a URL's text.
fn expand(text: &str, project: &Path) -> String {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let project = project.to_string_lossy();
    text.replace("$PROJECT_DIR$", &project)
        .replace("$ProjectFileDir$", &project)
        .replace("$USER_HOME$", &home)
}

/// One data source as a connection, its user's part, and whether a
/// password was cut out of its URL.
fn source(
    name: &str,
    uuid: &str,
    children: &Children,
    project: &Path,
    root: &Path,
) -> Result<(Connection, Local, bool), String> {
    let raw = children
        .get("jdbc-url")
        .map(String::as_str)
        .unwrap_or_default();
    let (text, password) = url::strip_password(&expand(raw, project));
    let parts = url::parse(&text).map_err(|e| format!("its URL: {e}"))?;
    let driver = match children.get("driver-ref") {
        Some(id) if !id.is_empty() => driver_of(id),
        _ => Driver::of_scheme(&parts.scheme).unwrap_or(Driver::Other(parts.scheme.clone())),
    };
    if !driver.is_supported() {
        return Err(format!("WEEP has no driver for `{}`", driver.id()));
    }
    if !driver.takes_scheme(&parts.scheme) {
        return Err(format!("its URL is not one of {}", driver.name()));
    }
    let mut connection = Connection {
        id: uuid.to_string(),
        name: name.to_string(),
        driver: driver.clone(),
        ..Connection::default()
    };
    let mut local = Local::default();
    if driver.is_file() {
        let path = parts.path.trim();
        connection.file = Some(if path.is_empty() || path == MEMORY {
            MEMORY.to_string()
        } else {
            store_path(root, &resolve_path(project, path))
        });
    } else {
        let mut params = parts.params.clone();
        let url_user = params.remove("user").or(parts.user.clone());
        connection.ssl = ssl_of_params(&mut params).map_err(|e| format!("its URL: {e}"))?;
        if params.is_empty() {
            connection.host = parts.host.clone();
            connection.port = parts.port;
            connection.database = parts.database.clone();
        } else {
            // Parameters the fields have no place for: the URL stays.
            let bare = text.trim();
            let bare = match bare.get(..5) {
                Some(head) if head.eq_ignore_ascii_case("jdbc:") => &bare[5..],
                _ => bare,
            };
            connection.url = Some(bare.to_string());
        }
        let file = |key: &str| {
            children
                .get(key)
                .filter(|text| !text.is_empty())
                .map(|text| store_path(root, &resolve_path(project, &expand(text, project))))
        };
        // `<ssl-config>`, where it is on: over the URL's.
        if children
            .get("ssl-config/enabled")
            .is_some_and(|v| v == "true")
        {
            let mut ssl = connection.ssl.take().unwrap_or_default();
            if let Some(mode) = children
                .get("ssl-config/mode")
                .and_then(|m| SslMode::parse(m))
            {
                ssl.mode = mode;
            }
            ssl.ca = file("ssl-config/ca-cert").or(ssl.ca);
            ssl.cert = file("ssl-config/client-cert").or(ssl.cert);
            ssl.key = file("ssl-config/client-key").or(ssl.key);
            connection.ssl = Some(ssl);
        }
        // `<ssh-properties>` that names its host.
        let host = children
            .get("ssh-properties/proxy-host")
            .filter(|host| !host.is_empty());
        if let (true, Some(host)) = (
            children
                .get("ssh-properties/enabled")
                .is_some_and(|v| v == "true"),
            host,
        ) {
            let auth = match children.get("ssh-properties/auth-type").map(String::as_str) {
                Some("PASSWORD") => SshAuth::Password,
                Some("KEY_PAIR") => SshAuth::Key,
                _ => SshAuth::Agent,
            };
            connection.ssh = Some(Ssh {
                host: host.clone(),
                port: children
                    .get("ssh-properties/proxy-port")
                    .and_then(|port| port.parse().ok())
                    .filter(|port| *port != 22),
                user: children
                    .get("ssh-properties/user")
                    .filter(|user| !user.is_empty())
                    .cloned(),
                auth,
                key: match auth {
                    SshAuth::Key => file("ssh-properties/key-file"),
                    _ => None,
                },
                ..Ssh::default()
            });
        }
        local.user = children
            .get("user-name")
            .filter(|user| !user.is_empty())
            .cloned()
            .or(url_user);
        local.auth = match children.get("auth-provider").map(String::as_str) {
            Some("no-auth") => Auth::None,
            Some("pgpass") => Auth::Pgpass,
            _ => Auth::Password,
        };
    }
    connection.options.read_only = children.get("read-only").is_some_and(|v| v == "true");
    if children.get("auto-commit").is_some_and(|v| v == "false") {
        connection.options.transactions = Transactions::Manual;
    }
    if let Some(comment) = children.get("comment").filter(|c| !c.is_empty()) {
        connection.comment = Some(comment.clone());
    }
    Ok((connection, local, password.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // WEEP's own fixture, in the shape DataGrip writes.
    const SHARED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<project version="4">
  <component name="DataSourceManagerImpl" format="xml" multifile-model="true">
    <data-source source="LOCAL" name="orders" uuid="11111111-2222-4333-8444-555555555555">
      <driver-ref>sqlite.xerial</driver-ref>
      <synchronize>true</synchronize>
      <jdbc-driver>org.sqlite.JDBC</jdbc-driver>
      <jdbc-url>jdbc:sqlite:$PROJECT_DIR$/data/orders.sqlite</jdbc-url>
      <working-dir>$ProjectFileDir$</working-dir>
    </data-source>
    <data-source source="LOCAL" name="warehouse" uuid="aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee">
      <driver-ref>duckdb</driver-ref>
      <jdbc-url>jdbc:duckdb:</jdbc-url>
      <read-only>true</read-only>
    </data-source>
    <data-source source="LOCAL" name="billing@pg" uuid="99999999-8888-4777-8666-555555555555">
      <driver-ref>postgresql</driver-ref>
      <jdbc-url>jdbc:postgresql://pg.example:6543/billing</jdbc-url>
      <auto-commit>false</auto-commit>
    </data-source>
    <data-source source="LOCAL" name="tuned" uuid="12121212-3434-4565-8787-909090909090">
      <driver-ref>postgresql</driver-ref>
      <jdbc-url>jdbc:postgresql://pg.example/billing?user=carl&amp;password=letmein&amp;sslmode=require</jdbc-url>
    </data-source>
    <data-source source="LOCAL" name="legacy" uuid="13131313-1313-4131-8131-131313131313">
      <driver-ref>oracle.19</driver-ref>
      <jdbc-url>jdbc:oracle:thin:@ora:1521:XE</jdbc-url>
    </data-source>
  </component>
</project>"#;

    const LOCAL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<project version="4">
  <component name="dataSourceStorageLocal">
    <data-source name="billing@pg" uuid="99999999-8888-4777-8666-555555555555">
      <secret-storage>master_key</secret-storage>
      <user-name>dora</user-name>
      <auth-provider>pgpass</auth-provider>
    </data-source>
  </component>
</project>"#;

    #[test]
    fn a_projects_data_sources_become_connections() {
        let project = Path::new("/home/dora/billing");
        let imported = parse(SHARED, Some(LOCAL), project, project).unwrap();
        assert_eq!(imported.passwords, 1);
        assert_eq!(imported.skipped.len(), 1);
        assert_eq!(imported.skipped[0].0, "legacy");
        assert!(
            imported.skipped[0].1.contains("oracle"),
            "{:?}",
            imported.skipped
        );
        let rows = &imported.rows;
        assert_eq!(rows.len(), 4);
        let (orders, _) = &rows[0];
        assert_eq!(orders.id, "11111111-2222-4333-8444-555555555555");
        assert_eq!(orders.driver, Driver::Sqlite);
        assert_eq!(orders.file.as_deref(), Some("data/orders.sqlite"));
        let (warehouse, _) = &rows[1];
        assert_eq!(warehouse.file.as_deref(), Some(MEMORY));
        assert!(warehouse.options.read_only);
        let (billing, local) = &rows[2];
        assert_eq!(billing.host.as_deref(), Some("pg.example"));
        assert_eq!(billing.port, Some(6543));
        assert_eq!(billing.database.as_deref(), Some("billing"));
        assert_eq!(billing.url, None);
        assert_eq!(billing.options.transactions, Transactions::Manual);
        assert_eq!(local.user.as_deref(), Some("dora"));
        assert_eq!(local.auth, Auth::Pgpass);
        // `sslmode` is the connection's `ssl`, so the URL becomes the
        // fields; the user is the URL's here, and no password is taken.
        let (tuned, local) = &rows[3];
        assert_eq!(tuned.url, None);
        assert_eq!(tuned.host.as_deref(), Some("pg.example"));
        assert_eq!(
            tuned.ssl.as_ref().map(|ssl| ssl.mode),
            Some(SslMode::Require)
        );
        assert_eq!(local.user.as_deref(), Some("carl"));
        let all = format!("{imported:?}");
        assert!(!all.contains("letmein"), "{all}");
    }

    #[test]
    fn the_encryption_and_the_tunnel_come_with_a_data_source() {
        let clip = "#DataSourceSettings#\n\
            <data-source name=\"vault\" uuid=\"v-1\"><driver-ref>postgresql</driver-ref>\
            <jdbc-url>jdbc:postgresql://pg.internal/vault?sslmode=require&amp;application_name=x</jdbc-url>\
            <ssl-config><ca-cert>$PROJECT_DIR$/certs/ca.pem</ca-cert>\
            <client-cert>/etc/me.crt</client-cert><client-key>/etc/me.key</client-key>\
            <enabled>true</enabled><mode>VERIFY_FULL</mode></ssl-config>\
            <ssh-properties><enabled>true</enabled><proxy-host>bastion</proxy-host>\
            <proxy-port>2222</proxy-port><user>ops</user><auth-type>KEY_PAIR</auth-type>\
            <key-file>$PROJECT_DIR$/keys/id</key-file></ssh-properties></data-source>\n\
            <data-source name=\"shared\"><driver-ref>mysql.8</driver-ref>\
            <jdbc-url>jdbc:mysql://db:3306/shop</jdbc-url>\
            <ssh-properties><enabled>true</enabled><ssh-config-id>c-9</ssh-config-id></ssh-properties>\
            </data-source>";
        let project = Path::new("/p");
        let imported = parse(clip, None, project, project).unwrap();
        let (vault, _) = &imported.rows[0];
        // Another parameter keeps the URL; `sslmode` is the `ssl` all the
        // same, and `<ssl-config>` over it.
        assert_eq!(
            vault.url.as_deref(),
            Some("postgresql://pg.internal/vault?sslmode=require&application_name=x")
        );
        let ssl = vault.ssl.as_ref().unwrap();
        assert_eq!(ssl.mode, SslMode::VerifyFull);
        assert_eq!(ssl.ca.as_deref(), Some("certs/ca.pem"));
        assert_eq!(ssl.key.as_deref(), Some("/etc/me.key"));
        let ssh = vault.ssh.as_ref().unwrap();
        assert_eq!(
            (ssh.host.as_str(), ssh.port, ssh.user.as_deref(), ssh.auth),
            ("bastion", Some(2222), Some("ops"), SshAuth::Key)
        );
        assert_eq!(ssh.key.as_deref(), Some("keys/id"));
        // DataGrip's own SSH configuration is not in the project: said.
        assert!(imported.rows[1].0.ssh.is_none());
        assert_eq!(imported.notes.len(), 1);
        assert_eq!(imported.notes[0].0, "shared");
    }

    #[test]
    fn a_file_outside_the_workspace_is_absolute() {
        let imported = parse(
            SHARED,
            None,
            Path::new("/srv/other"),
            Path::new("/home/dora/w"),
        )
        .unwrap();
        assert_eq!(
            imported.rows[0].0.file.as_deref(),
            Some("/srv/other/data/orders.sqlite")
        );
        // No per-user file: no user.
        assert_eq!(imported.rows[2].1.user, None);
    }

    #[test]
    fn the_clipboards_form_is_read_too() {
        let clip = "#DataSourceSettings#\n#LocalDataSource: scratch\n<data-source source=\"LOCAL\" name=\"scratch\" uuid=\"x-1\">\n  <driver-ref>sqlite.xerial</driver-ref>\n  <jdbc-url>jdbc:sqlite:/tmp/scratch.db</jdbc-url>\n  <user-name>nobody</user-name>\n</data-source>\n<data-source name=\"two\"><driver-ref>duckdb</driver-ref><jdbc-url>jdbc:duckdb:/tmp/two.duckdb</jdbc-url></data-source>";
        let imported = parse(clip, None, Path::new("/w"), Path::new("/w")).unwrap();
        assert_eq!(imported.rows.len(), 2);
        assert_eq!(imported.rows[0].0.file.as_deref(), Some("/tmp/scratch.db"));
        // A file database has no user.
        assert_eq!(imported.rows[0].1, Local::default());
        assert_eq!(imported.rows[1].0.id, "");
    }

    #[test]
    fn mysql_and_mariadb_data_sources_come_by_their_ids() {
        let clip = "#DataSourceSettings#\n\
            <data-source name=\"shop\"><driver-ref>mysql.8</driver-ref>\
            <jdbc-url>jdbc:mysql://db.example:3307/shop</jdbc-url><user-name>ann</user-name></data-source>\n\
            <data-source name=\"old\"><driver-ref>mysql</driver-ref>\
            <jdbc-url>jdbc:mysql://localhost/legacy</jdbc-url></data-source>\n\
            <data-source name=\"maria\"><driver-ref>mariadb</driver-ref>\
            <jdbc-url>jdbc:mariadb://maria:3306/stock</jdbc-url></data-source>\n\
            <data-source name=\"mixed\"><driver-ref>mysql.8</driver-ref>\
            <jdbc-url>jdbc:mariadb://maria/stock</jdbc-url></data-source>";
        let imported = parse(clip, None, Path::new("/w"), Path::new("/w")).unwrap();
        assert_eq!(imported.skipped, []);
        type Place = (String, Option<String>, Option<u16>, Option<String>);
        let rows: Vec<Place> = imported
            .rows
            .iter()
            .map(|(c, _)| {
                (
                    c.driver.id().to_string(),
                    c.host.clone(),
                    c.port,
                    c.database.clone(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "mysql.8".into(),
                    Some("db.example".into()),
                    Some(3307),
                    Some("shop".into())
                ),
                (
                    "mysql.8".into(),
                    Some("localhost".into()),
                    None,
                    Some("legacy".into())
                ),
                (
                    "mariadb".into(),
                    Some("maria".into()),
                    Some(3306),
                    Some("stock".into())
                ),
                (
                    "mysql.8".into(),
                    Some("maria".into()),
                    None,
                    Some("stock".into())
                ),
            ]
        );
        assert_eq!(imported.rows[0].1.user.as_deref(), Some("ann"));
    }

    #[test]
    fn what_is_not_datagrips_says_so() {
        assert!(parse("<project/>", None, Path::new("/"), Path::new("/")).is_err());
        assert!(parse("<data-source", None, Path::new("/"), Path::new("/"))
            .unwrap_err()
            .contains("does not parse"));
        let no_url = "<data-source name=\"a\"><driver-ref>postgresql</driver-ref></data-source>";
        let imported = parse(no_url, None, Path::new("/"), Path::new("/")).unwrap();
        assert_eq!(imported.skipped[0].0, "a");
    }

    #[test]
    fn a_driver_variant_is_its_driver() {
        assert_eq!(driver_of("sqlite.xerial"), Driver::Sqlite);
        assert_eq!(driver_of("postgresql.aws_wrapper"), Driver::Postgresql);
        assert_eq!(driver_of("duckdb"), Driver::Duckdb);
        assert_eq!(driver_of("mysql.8"), Driver::Mysql);
        assert_eq!(driver_of("mysql"), Driver::Mysql);
        assert_eq!(driver_of("mysql.cloud_sql.8"), Driver::Mysql);
        assert_eq!(driver_of("mariadb"), Driver::Mariadb);
        assert_eq!(driver_of("mariadb.aws_wrapper"), Driver::Mariadb);
        assert_eq!(driver_of("h2.unified"), Driver::Other("h2.unified".into()));
    }

    #[test]
    fn a_folder_is_the_project_or_its_idea() {
        let dir = tempfile::tempdir().unwrap();
        let idea = dir.path().join(".idea");
        std::fs::create_dir_all(&idea).unwrap();
        std::fs::write(idea.join("dataSources.xml"), SHARED).unwrap();
        std::fs::write(idea.join("dataSources.local.xml"), LOCAL).unwrap();
        let by_project = read_folder(dir.path(), dir.path()).unwrap();
        let by_idea = read_folder(&idea, dir.path()).unwrap();
        assert_eq!(by_project, by_idea);
        assert_eq!(
            by_project.rows[0].0.file.as_deref(),
            Some("data/orders.sqlite")
        );
        assert_eq!(by_project.rows[2].1.user.as_deref(), Some("dora"));
        let empty = tempfile::tempdir().unwrap();
        assert!(read_folder(empty.path(), empty.path())
            .unwrap_err()
            .contains("no .idea/dataSources.xml"));
    }
}
