use std::{io, path::PathBuf};

#[cfg(windows)]
pub fn folder() -> io::Result<PathBuf> {
    use std::{
        ffi::{OsString, c_void},
        os::windows::ffi::OsStringExt,
        ptr::null_mut,
    };
    #[repr(C)]
    struct Browse {
        owner: *mut c_void,
        root: *mut c_void,
        display: *mut u16,
        title: *const u16,
        flags: u32,
        callback: *mut c_void,
        param: isize,
        image: i32,
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHBrowseForFolderW(info: *mut Browse) -> *mut c_void;
        fn SHGetPathFromIDListW(id: *mut c_void, out: *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn OleInitialize(reserved: *mut c_void) -> i32;
        fn OleUninitialize();
        fn CoTaskMemFree(ptr: *mut c_void);
    }
    let mut path = [0u16; 260];
    let title: Vec<_> = "L2 Next - Select client folder (read only)\0"
        .encode_utf16()
        .collect();
    let mut info = Browse {
        owner: null_mut(),
        root: null_mut(),
        display: null_mut(),
        title: title.as_ptr(),
        flags: 0x51,
        callback: null_mut(),
        param: 0,
        image: 0,
    };
    // Shell owns the dialog. The PIDL belongs to this apartment until freed.
    let ok = unsafe {
        if OleInitialize(null_mut()) < 0 {
            return Err(io::Error::other("Folder dialog unavailable"));
        }
        let id = SHBrowseForFolderW(&mut info);
        let ok = !id.is_null() && SHGetPathFromIDListW(id, path.as_mut_ptr()) != 0;
        CoTaskMemFree(id);
        OleUninitialize();
        ok
    };
    if !ok {
        return Err(io::Error::other("No folder selected"));
    }
    Ok(OsString::from_wide(&path[..path.iter().position(|&x| x == 0).unwrap_or(260)]).into())
}

#[cfg(not(windows))]
pub fn folder() -> io::Result<PathBuf> {
    Err(io::Error::other("Use --source-add on the host"))
}

#[cfg(windows)]
pub fn digest(bytes: &[u8]) -> std::io::Result<String> {
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptHashCertificate2(
            alg: *const u16,
            flags: u32,
            reserved: *mut std::ffi::c_void,
            bytes: *const u8,
            len: u32,
            out: *mut u8,
            size: *mut u32,
        ) -> i32;
    }
    let mut hash = [0u8; 32];
    let mut size = 32;
    let alg: Vec<_> = "SHA256\0".encode_utf16().collect();
    // Package length is bounded before this call. The OS writes at most size bytes.
    let ok = unsafe {
        CryptHashCertificate2(
            alg.as_ptr(),
            0,
            std::ptr::null_mut(),
            bytes.as_ptr(),
            bytes.len() as u32,
            hash.as_mut_ptr(),
            &mut size,
        )
    };
    if ok == 0 || size != 32 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(blake3::Hash::from_bytes(hash).to_hex().to_string())
}
#[cfg(not(windows))]
pub fn digest(bytes: &[u8]) -> std::io::Result<String> {
    Ok(blake3::hash(bytes).to_hex().to_string())
}
