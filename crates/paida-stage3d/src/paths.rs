//! Use the same slash-separated asset names on all desktop and service hosts.
//! Older stage files may have used the native Windows separator.
use serde::{Deserialize, Deserializer, Serializer, ser::Error};
use std::path::{Path, PathBuf};

fn portable(path: &Path) -> Option<String> {
    path.to_str().map(|s| s.replace('\\', "/"))
}

pub(super) fn serialize<S: Serializer>(path: &Path, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(&portable(path).ok_or_else(|| S::Error::custom("invalid stage asset path"))?)
}

pub(super) fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<PathBuf, D::Error> {
    Ok(String::deserialize(input)?.replace('\\', "/").into())
}

pub(super) mod optional {
    use super::*;
    pub(crate) fn serialize<S: Serializer>(
        path: &Option<PathBuf>,
        out: S,
    ) -> Result<S::Ok, S::Error> {
        match path {
            Some(p) => super::serialize(p, out),
            None => out.serialize_none(),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        input: D,
    ) -> Result<Option<PathBuf>, D::Error> {
        Ok(Option::<String>::deserialize(input)?.map(|s| s.replace('\\', "/").into()))
    }
}
