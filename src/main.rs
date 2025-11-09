use std::{env, fs::{self,File}, io::{self, Read, Seek, SeekFrom, Cursor}, path::Path};
use zip::{self,ZipArchive};
use rlua::{self, Lua};

fn extract(name:&String,output_dir: &str) {
    let fname = std::path::Path::new(name);
    let file = fs::File::open(fname).unwrap();

    let mut archive = zip::ZipArchive::new(file).expect("Failed Extraction");
    
    let _ = fs::remove_dir_all(".luapack");

    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let outpath = match file.enclosed_name() {
            Some(path) => Path::new(output_dir).join(path),
            None => continue,
        };

        if file.is_dir() {
            fs::create_dir_all(&outpath).unwrap();
        } else {
            if let Some(p) = outpath.parent() {
                if !p.exists() {
                    fs::create_dir_all(p).unwrap();
                }
            }
            let mut outfile = fs::File::create(&outpath).unwrap();
            io::copy(&mut file, &mut outfile).unwrap();
        }

        // Get and Set permissions
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            if let Some(mode) = file.unix_mode() {
                fs::set_permissions(&outpath, fs::Permissions::from_mode(mode)).unwrap();
            }
        }
    }
}

pub fn extract_self(output_dir: &str) -> io::Result<()> {
    // Open our own executable
    let exe_path = std::env::current_exe()?;
    let mut exe_file = File::open(&exe_path)?;

    // ZIP spec says EOCD (end of central directory) must be within last 65,535 bytes
    const EOCD_SEARCH_RANGE: u64 = 1024 * 70; // a bit extra

    // Find file size
    let file_size = exe_file.metadata()?.len();

    // Seek to near the end (or start if file is smaller)
    let seek_from = if file_size > EOCD_SEARCH_RANGE {
        SeekFrom::End(-(EOCD_SEARCH_RANGE as i64))
    } else {
        SeekFrom::Start(0)
    };
    exe_file.seek(seek_from)?;

    // Read the tail
    let mut tail = Vec::new();
    exe_file.read_to_end(&mut tail)?;

    // Find the EOCD signature 0x06054b50 (PK\005\006)
    let eocd_signature = [0x50, 0x4B, 0x05, 0x06];
    let _eocd_pos = tail
        .windows(4)
        .rposition(|w| w == eocd_signature)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "No ZIP archive found"))?;

    // The ZIP actually starts *before* that, so we need to find the start of the first local file header (PK\003\004)
    let local_header_sig = [0x50, 0x4B, 0x03, 0x04];
    let local_pos = tail
        .windows(4)
        .position(|w| w == local_header_sig)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "No ZIP local file header found"))?;

    // Get the absolute position of the ZIP start in the full file
    let zip_start = file_size.saturating_sub(tail.len() as u64) + local_pos as u64;

    // Seek to ZIP start and read into memory (can also stream if desired)
    exe_file.seek(SeekFrom::Start(zip_start))?;
    let mut zip_data = Vec::new();
    exe_file.read_to_end(&mut zip_data)?;

    // Read the ZIP from that point
    let mut cursor = Cursor::new(zip_data);
    let mut archive = ZipArchive::new(&mut cursor)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid ZIP data"))?;

    // Extract all files
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let outpath = std::path::Path::new(output_dir).join(file.name());

        if file.name().ends_with('/') {
            std::fs::create_dir_all(&outpath)?;
        } else {
            if let Some(p) = outpath.parent() {
                std::fs::create_dir_all(p)?;
            }
            let mut outfile = File::create(&outpath)?;
            io::copy(&mut file, &mut outfile)?;
        }
    }

    Ok(())
}

fn main() {
    let args:Vec<String> = env::args().collect();

    if args.len() == 1 {
        let _ = extract_self("./.luapack");
        let _ = env::set_current_dir("./.luapack");
        if !Path::new("./.luapack").exists() {
            println!("No target to run");
            return;
        }
    } else {
        if Path::new(&args[1]).is_file(){
            extract(&args[1],"./.luapack");
            let _ = env::set_current_dir("./.luapack");
        } else {
            let _ = env::set_current_dir(&args[1]);
        }
    }


    let vm = Lua::new();
    let maincode = fs::read_to_string("main.lua").expect("Unable to read main.lua");
    let chunk = vm.load(maincode);
    let _ = chunk.exec();
}
