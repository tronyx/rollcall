//! What kind of network Windows has this one for. The firewall lets phones in
//! on a private one only, and a new Wi-Fi network is public until someone
//! says otherwise.

use std::ffi::c_void;
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows_sys::core::{GUID, HRESULT};

/// Where Windows' settings have it.
pub const SETTINGS: &str = "ms-settings:network";

/// NetFwPolicy2 and its interface INetFwPolicy2 (netfw.h).
const CLASS: GUID = GUID::from_u128(0xe2b3c97f_6ae1_41ac_817a_f6f92166d7dd);
const INTERFACE: GUID = GUID::from_u128(0x98325047_c671_4174_8d81_defcd3f03186);
/// NET_FW_PROFILE2_PRIVATE
const PRIVATE: i32 = 2;

/// The start of INetFwPolicy2's table: IUnknown's three functions,
/// IDispatch's four, and the first of its own.
#[repr(C)]
struct Table {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    dispatch: [usize; 4],
    current_profile_types: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

/// Whether a network this PC is on is private. None when Windows doesn't say.
/// Call it on a thread of its own: it sets up COM there.
pub fn is_private() -> Option<bool> {
    // SAFETY: COM is set up on this thread before it is used, and let go of
    // as often. What `CoCreateInstance` gives is an INetFwPolicy2, whose
    // table starts as above, until it is released.
    unsafe {
        if CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) < 0 {
            return None;
        }
        let mut policy: *mut c_void = std::ptr::null_mut();
        let made = CoCreateInstance(
            &CLASS,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &INTERFACE,
            &mut policy,
        );
        let mut kinds = None;
        if made >= 0 && !policy.is_null() {
            let table = &**policy.cast::<*const Table>();
            let mut found = 0;
            if (table.current_profile_types)(policy, &mut found) >= 0 {
                kinds = Some(found);
            }
            (table.release)(policy);
        }
        CoUninitialize();
        kinds.map(|kinds| kinds & PRIVATE != 0)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_says_what_kind_of_network_it_is() {
        // Which one is the machine's own business.
        std::thread::spawn(|| assert!(super::is_private().is_some()))
            .join()
            .unwrap();
    }
}
