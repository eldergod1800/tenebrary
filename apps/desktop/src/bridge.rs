#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, version)]
        type AppInfo = super::AppInfoRust;
    }
}

pub struct AppInfoRust {
    version: cxx_qt_lib::QString,
}

impl Default for AppInfoRust {
    fn default() -> Self {
        Self { version: cxx_qt_lib::QString::from(env!("CARGO_PKG_VERSION")) }
    }
}
