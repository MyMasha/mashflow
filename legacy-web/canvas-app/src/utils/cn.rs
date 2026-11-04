//! `cn(...)` = `twMerge(clsx(...))`.

pub trait ClassArg {
    fn push_into(&self, out: &mut Vec<String>);
}

impl ClassArg for &str {
    fn push_into(&self, out: &mut Vec<String>) {
        if !self.is_empty() {
            out.push((*self).to_string());
        }
    }
}

impl ClassArg for String {
    fn push_into(&self, out: &mut Vec<String>) {
        if !self.is_empty() {
            out.push(self.clone());
        }
    }
}

impl ClassArg for &String {
    fn push_into(&self, out: &mut Vec<String>) {
        if !self.is_empty() {
            out.push((*self).clone());
        }
    }
}

impl<T: ClassArg> ClassArg for Option<T> {
    fn push_into(&self, out: &mut Vec<String>) {
        if let Some(v) = self {
            v.push_into(out);
        }
    }
}

/// `cond && "classes"`.
impl<T: ClassArg> ClassArg for (bool, T) {
    fn push_into(&self, out: &mut Vec<String>) {
        if self.0 {
            self.1.push_into(out);
        }
    }
}

/// `clsx` — joins truthy class arguments with a space.
#[macro_export]
macro_rules! clsx {
    ($($arg:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut parts: Vec<String> = Vec::new();
        $( $crate::utils::cn::ClassArg::push_into(&$arg, &mut parts); )*
        parts.join(" ")
    }};
}

/// `cn` — `twMerge(clsx(...))`.
#[macro_export]
macro_rules! cn {
    ($($arg:expr),* $(,)?) => {{
        $crate::utils::tw_merge::tw_merge(&$crate::clsx!($($arg),*))
    }};
}
