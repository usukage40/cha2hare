use crate::error::{Error, Result};
use crate::install::manifest::Archive;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

const CHUNK: usize = 64 * 1024;

/// why: 归档成员可能带多级目录，只取最后一段文件名落盘，避免在使用方目录里重建整棵树。
pub fn extract(archive: Archive, source: &Path, destination: &Path) -> Result<()> {
    match archive {
        Archive::Raw => copy(source, destination),
        Archive::Gzip => gunzip(source, destination),
        Archive::TarGz { member } => untar_gz(source, destination, member),
        Archive::TarXz { member } => untar_xz(source, destination, member),
        Archive::Zip { member } => unzip(source, destination, member),
    }
}

fn copy(source: &Path, destination: &Path) -> Result<()> {
    std::fs::copy(source, destination)
        .map(|_| ())
        .map_err(|err| Error::io(destination, err))
}

fn gunzip(source: &Path, destination: &Path) -> Result<()> {
    let file = File::open(source).map_err(|err| Error::io(source, err))?;
    let decoder = flate2::read::GzDecoder::new(file);
    write_stream(decoder, destination)
}

fn write_stream(mut reader: impl Read, destination: &Path) -> Result<()> {
    let mut out = File::create(destination).map_err(|err| Error::io(destination, err))?;
    std::io::copy(&mut reader, &mut out).map_err(|err| Error::io(destination, err))?;
    out.flush().map_err(|err| Error::io(destination, err))
}

fn untar_gz(source: &Path, destination: &Path, member: &str) -> Result<()> {
    let file = File::open(source).map_err(|err| Error::io(source, err))?;
    let decoder = flate2::read::GzDecoder::new(file);
    untar(decoder, destination, member)
}

// why: lzma-rs只提供推式解码，只能先解成中间tar再找成员，多占一份临时空间换取单一依赖。
fn untar_xz(source: &Path, destination: &Path, member: &str) -> Result<()> {
    let intermediate = destination.with_extension("tar");
    {
        let mut input =
            std::io::BufReader::new(File::open(source).map_err(|err| Error::io(source, err))?);
        let mut output =
            File::create(&intermediate).map_err(|err| Error::io(&intermediate, err))?;
        lzma_rs::xz_decompress(&mut input, &mut output)
            .map_err(|err| Error::archive(source, format!("{err:?}")))?;
        output
            .flush()
            .map_err(|err| Error::io(&intermediate, err))?;
    }
    let result = untar(
        File::open(&intermediate).map_err(|err| Error::io(&intermediate, err))?,
        destination,
        member,
    );
    let _ = std::fs::remove_file(&intermediate);
    result
}

fn untar(reader: impl Read, destination: &Path, member: &str) -> Result<()> {
    let mut archive = tar::Archive::new(reader);
    let entries = archive
        .entries()
        .map_err(|err| Error::archive(destination, err.to_string()))?;
    for entry in entries {
        let mut entry = entry.map_err(|err| Error::archive(destination, err.to_string()))?;
        let path = entry
            .path()
            .map_err(|err| Error::archive(destination, err.to_string()))?
            .to_path_buf();
        if !path.ends_with(member) {
            continue;
        }
        let mut out = File::create(destination).map_err(|err| Error::io(destination, err))?;
        std::io::copy(&mut entry, &mut out).map_err(|err| Error::io(destination, err))?;
        return out.flush().map_err(|err| Error::io(destination, err));
    }
    Err(Error::archive(
        destination,
        format!("归档中找不到 {member}"),
    ))
}

fn unzip(source: &Path, destination: &Path, member: &str) -> Result<()> {
    let file = File::open(source).map_err(|err| Error::io(source, err))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|err| Error::archive(source, err.to_string()))?;
    let names: Vec<(usize, String)> = (0..archive.len())
        .filter_map(|index| {
            let name = archive.name_for_index(index)?.ok()?;
            Some((index, name.into_owned()))
        })
        .collect();
    let index = names
        .iter()
        .find(|(_, name)| name.ends_with(member))
        .map(|(index, _)| *index)
        .ok_or_else(|| Error::archive(destination, format!("归档中找不到 {member}")))?;
    let mut entry = archive
        .by_index(index)
        .map_err(|err| Error::archive(source, err.to_string()))?;
    let mut out = File::create(destination).map_err(|err| Error::io(destination, err))?;
    let mut chunk = vec![0u8; CHUNK];
    loop {
        let read = entry
            .read(&mut chunk)
            .map_err(|err| Error::archive(source, err.to_string()))?;
        if read == 0 {
            break;
        }
        out.write_all(&chunk[..read])
            .map_err(|err| Error::io(destination, err))?;
    }
    out.flush().map_err(|err| Error::io(destination, err))
}

#[cfg(test)]
mod tests {
    use super::extract;
    use crate::install::manifest::Archive;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cha2hare-extract-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn tar_gz(path: &std::path::Path, member: &str, body: &[u8]) {
        let file = std::fs::File::create(path).unwrap();
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header.set_size(body.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        builder.append_data(&mut header, member, body).unwrap();
        builder.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn copies_raw_binaries() {
        let dir = scratch("raw");
        let source = dir.join("tool.bin");
        let destination = dir.join("tool");
        std::fs::write(&source, b"binary").unwrap();
        extract(Archive::Raw, &source, &destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"binary");
    }

    #[test]
    fn unpacks_gzip_streams() {
        use std::io::Write;
        let dir = scratch("gzip");
        let source = dir.join("tool.gz");
        let destination = dir.join("tool");
        let file = std::fs::File::create(&source).unwrap();
        let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        encoder.write_all(b"payload").unwrap();
        encoder.finish().unwrap();
        extract(Archive::Gzip, &source, &destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"payload");
    }

    #[test]
    fn finds_member_inside_tar_gz() {
        let dir = scratch("targz");
        let source = dir.join("node.tar.gz");
        let destination = dir.join("node");
        tar_gz(&source, "pkg/bin/node", b"node");
        extract(Archive::TarGz { member: "bin/node" }, &source, &destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"node");
    }

    #[test]
    fn reports_missing_member() {
        let dir = scratch("missing");
        let source = dir.join("empty.tar.gz");
        let destination = dir.join("node");
        tar_gz(&source, "pkg/bin/other", b"x");
        let err =
            extract(Archive::TarGz { member: "bin/node" }, &source, &destination).unwrap_err();
        assert!(format!("{err}").contains("找不到"), "{err}");
    }

    #[test]
    fn renames_zip_members_to_plain_file() {
        use std::io::Write;
        let dir = scratch("zip");
        let source = dir.join("pkg.zip");
        let destination = dir.join("ffmpeg");
        let file = std::fs::File::create(&source).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer.start_file("pkg/bin/ffmpeg", options).unwrap();
        writer.write_all(b"ff").unwrap();
        writer.finish().unwrap();
        extract(
            Archive::Zip {
                member: "bin/ffmpeg",
            },
            &source,
            &destination,
        )
        .unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"ff");
    }
}
