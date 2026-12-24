use jni::{Env, errors::Result, strings::JNIString};

pub(crate) fn throw_new(
    env: &mut Env<'_>,
    class_name: &str,
    message: impl Into<String>,
) -> Result<()> {
    let class_name = JNIString::from(class_name);
    let class = env.find_class(class_name)?;
    let message = JNIString::from(message.into());
    env.throw_new(class, message)
}
