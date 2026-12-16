//! Steam Auto-Cloud scans GameInstall/save/*. Keep RFVP slots apart from
//! original saves, other script revisions and local rewind checkpoints.
use crate::host_api::{std_fs::StdDir, RfvpStorage, RfvpResult, RfvpError};
use std::{fs, path::{Path,PathBuf}};

pub(super) struct SteamSaves {
    local: StdDir,
    cloud: StdDir,
    temp: PathBuf,
    dir: PathBuf,
    prefix: &'static str,
}

fn valid(name: &str) -> bool {
    name == "rfvp_global.bin" || name.strip_prefix("rfvp_s")
        .and_then(|s| s.strip_suffix(".bin"))
        .is_some_and(|s| s.len()==3 && s.bytes().all(|b| b.is_ascii_digit()))
}

impl SteamSaves {
    pub(super) fn new(root: &Path, data: &Path, official: bool) -> anyhow::Result<Self> {
        let dir = root.join("save");
        fs::create_dir_all(&dir)?;
        let saves = Self { cloud: StdDir::new(&dir), temp: data.to_owned(), dir, local: StdDir::new(data),
            prefix: if official { "sm118_" } else { "sm102_" } };
        // Seed an empty cloud profile once. Never merge stale local slots into
        // a downloaded profile or resurrect deleted saves on subsequent runs.
        let marker = data.join("steam-imported");
        if !marker.exists() {
            let list = saves.list("save").map_err(|_| anyhow::anyhow!("无法读取 Steam 存档目录"))?;
            let old = data.join("save");
            let pending = data.join("steam-import-pending");
            if (list.is_empty() || pending.exists()) && old.is_dir() {
                fs::write(&pending,b"1")?;
                let mut files = Vec::new();
                for entry in fs::read_dir(old)? {
                    let entry = entry?;
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if entry.file_type()?.is_file() && valid(&name) {
                        files.push((name,entry.path()));
                    }
                }
                for (name, source) in files {
                    let target = saves.dir.join(format!("{}{name}",saves.prefix));
                    if target.exists() {continue;}
                    let tmp = data.join(format!("import-{name}.tmp"));
                    fs::copy(source, &tmp)?;
                    if let Err(e) = fs::hard_link(&tmp, &target) {
                        let _ = fs::remove_file(&tmp);
                        return Err(e.into());
                    }
                    fs::remove_file(tmp)?;
                }
            }
            fs::write(marker,b"1")?;
            let _ = fs::remove_file(pending);
        }
        Ok(saves)
    }

    fn route(&self,path:&str) -> RfvpResult<(&StdDir,String)> {
        if let Some(name) = path.strip_prefix("save/").filter(|n| valid(n)) {
            return Ok((&self.cloud,format!("{}{name}",self.prefix)));
        }
        if path.strip_prefix("rewind/").is_some_and(valid) {
            return Ok((&self.local,path.to_string()));
        }
        Err(RfvpError::NotFound)
    }
}

impl RfvpStorage for SteamSaves {
    fn read(&self,path:&str)->RfvpResult<Vec<u8>> {
        let (dir,name)=self.route(path)?;
        dir.read(&name)
    }
    fn read_prefix(&self,path:&str,len:usize)->RfvpResult<Vec<u8>> {
        let (dir,name)=self.route(path)?;
        dir.read_prefix(&name,len)
    }
    fn write(&self,path:&str,bytes:&[u8])->RfvpResult<()> {
        let (dir,name)=self.route(path)?;
        if path.starts_with("rewind/") {return dir.write(&name,bytes);}
        let tmp=self.temp.join(format!("{}.{}.tmp",name,std::process::id()));
        fs::write(&tmp,bytes).and_then(|_|fs::rename(&tmp,self.dir.join(name)))
            .map_err(|_|{let _=fs::remove_file(&tmp);RfvpError::Io})
    }
    fn exists(&self,path:&str)->bool {
        self.route(path).is_ok_and(|(dir,name)|dir.exists(&name))
    }
    fn remove(&self,path:&str)->RfvpResult<()> {
        let (dir,name)=self.route(path)?;
        dir.remove(&name)
    }
    fn list(&self,dir:&str)->RfvpResult<Vec<String>> {
        if dir=="rewind" {return self.local.list(dir);}
        if dir!="save" {return Err(RfvpError::NotFound);}
        Ok(self.cloud.list("")?.into_iter().filter_map(|n|
            n.strip_prefix(self.prefix).filter(|s|valid(s)).map(str::to_owned)
        ).collect())
    }
}

#[test]
fn steam_cloud_slots() {
    let root=std::env::temp_dir().join(format!("sakura-cloud-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let data=root.join("Steam-CN-118");
    fs::create_dir_all(data.join("save")).unwrap();
    fs::create_dir(root.join("save")).unwrap();
    fs::write(root.join("save/s901.bin"),b"native").unwrap();
    fs::write(data.join("save/rfvp_s060.bin"),b"local").unwrap();
    let a=SteamSaves::new(&root,&data,true).unwrap();
    assert_eq!(a.read("save/rfvp_s060.bin").unwrap(),b"local");
    assert!(!a.exists("save/s901.bin"));
    assert!(a.remove("save/s901.bin").is_err());
    for n in ["rfvp_global.bin","rfvp_s901.bin","rfvp_s906.bin","rfvp_s361.bin"] {
        let p=format!("save/{n}");
        a.write(&p,b"one").unwrap();
        a.write(&p,b"updated").unwrap();
        assert_eq!(a.read_prefix(&p,3).unwrap(),b"upd");
    }
    a.write("rewind/rfvp_s600.bin",b"private").unwrap();
    assert!(data.join("rewind/rfvp_s600.bin").is_file());
    a.remove("save/rfvp_s060.bin").unwrap();
    let other=root.join("other");
    fs::create_dir(&other).unwrap();
    assert!(SteamSaves::new(&root,&other,false).unwrap().list("save").unwrap().is_empty());
    let b=SteamSaves::new(&root,&other,true).unwrap();
    assert_eq!(b.list("save").unwrap().len(),4);
    assert_eq!(b.read("save/rfvp_s901.bin").unwrap(),b"updated");
    assert_eq!(fs::read(root.join("save/s901.bin")).unwrap(),b"native");
    assert_eq!(fs::read_dir(root.join("save")).unwrap().count(),5);
    fs::remove_dir_all(root).unwrap();
}
