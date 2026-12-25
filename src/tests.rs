use shaders::*;
use std::sync::Once;

static GLSLANG_INITIALIZATION: Once = Once::new();

fn init() {
    GLSLANG_INITIALIZATION.call_once(|| initialize().unwrap());
}

#[test]
fn test_linkage() {
    init();
}

#[cfg(feature = "build_dlls")]
#[test]
fn test_egl_dll_linkage() {
    use dlopen::symbor::Library;
    use egl::ffi;
    let lib = Library::open("libEGL.dll").unwrap();
    let GetError = unsafe { lib.symbol::<unsafe extern "C" fn() -> u32>("eglGetError") }.unwrap();
    assert_eq!(unsafe { GetError() }, ffi::SUCCESS);
}

#[cfg(feature = "egl")]
#[test]
fn test_egl_linkage() {
    use egl::ffi;
    assert_eq!(unsafe { ffi::GetError() } as u32, ffi::SUCCESS);
}

#[test]
fn test_translation_complex() {
    init();
    const FRAGMENT_SHADER: u32 = 0x8B30;
    let source = "
precision mediump float;
varying vec2 vTextureCoord;
uniform sampler2D uSampler;
void main() {
  gl_FragColor = texture2D(uSampler, vTextureCoord);
}
";
    let resources = BuiltInResources::default();
    let compiler = ShaderValidator::for_webgl(FRAGMENT_SHADER, Output::Glsl, &resources).unwrap();

    assert!(compiler.compile_and_translate(&[source]).is_ok());

    let map = compiler.uniform_name_map();
    let keys = map.keys().collect::<Vec<_>>();
    assert_eq!(keys, &["uSampler"], "name hashing map: {:?}", map)
}

#[test]
fn test_translation() {
    const SHADER: &'static str = "void main() {
gl_FragColor = vec4(0, 1, 0, 1);  // green
}";
    const EXPECTED: &'static str = r#"void main(){
  (gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0));
}
"#;
    const FRAGMENT_SHADER: u32 = 0x8B30;

    init();

    let resources = BuiltInResources::default();
    let compiler = ShaderValidator::for_webgl(FRAGMENT_SHADER, Output::Glsl, &resources).unwrap();

    let result = compiler.compile_and_translate(&[SHADER]).unwrap();
    // Use result.contains instead of equal because Angle may add some extensions such as
    // "#extension GL_ARB_gpu_shader5 : enable" on some platorms and compilation options.
    // See TranslatorGLSL.cpp for more details.
    assert!(result.contains(EXPECTED));
}

#[test]
fn test_translation_essl() {
    const SHADER: &'static str = "void main() {
gl_FragColor = vec4(0, 1, 0, 1);  // green
}";
    const EXPECTED: &'static str = r#"void main(){
  (gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0));
}
"#;
    const FRAGMENT_SHADER: u32 = 0x8B30;

    init();

    let compiler =
        ShaderValidator::for_webgl(FRAGMENT_SHADER, Output::Essl, &BuiltInResources::default())
            .expect("Failed to create a validator for essl");

    let result = compiler.compile_and_translate(&[SHADER]).unwrap();
    assert!(result.contains(EXPECTED));
}

fn translate_webgl2(source: &str, resources: &BuiltInResources) -> Result<String, String> {
    const FRAGMENT_SHADER: u32 = 0x8B30;

    init();

    let compiler =
        ShaderValidator::for_webgl2(FRAGMENT_SHADER, Output::Glsl330Core, resources).unwrap();
    let source = format!("#version 300 es\nprecision highp float;\n{source}");
    compiler
        .compile_and_translate(&[&source])
        .map_err(|_| compiler.info_log())
}

#[test]
fn test_size_of_a_variable() {
    // The size in the std140 layout, in bytes.
    for (declaration, size) in [
        ("uniform B { float a; } b;", 16),
        ("uniform B { float a; vec3 c; } b;", 32),
        ("uniform B { vec3 a; float c; } b;", 16),
        ("uniform B { float a; vec2 c; float d; } b;", 32),
        ("uniform B { float a[3]; } b;", 48),
        ("uniform B { float c; vec2 a[3]; float d; } b;", 80),
        ("uniform B { mat3 a; } b;", 48),
        ("uniform B { mat2x3 a[2]; } b;", 64),
        ("uniform B { vec4 a; } b[3];", 48),
        ("struct S { float a; }; uniform B { S s[3]; } b;", 48),
        (
            "struct S { vec3 a; vec2 c; }; uniform B { S s; float d; } b;",
            48,
        ),
        (
            "struct S { float a; }; struct T { S s[2]; float c; }; uniform B { T t[2]; } b;",
            96,
        ),
        ("float a[5];", 80),
        ("vec3 a;", 12),
    ] {
        let source = format!("{declaration} void main() {{}}");
        let mut resources = BuiltInResources::default();
        resources.MaxVariableSizeInBytes = size;
        let result = translate_webgl2(&source, &resources);
        assert!(result.is_ok(), "{} at {}: {:?}", declaration, size, result);

        resources.MaxVariableSizeInBytes = size - 1;
        let log = translate_webgl2(&source, &resources).expect_err(declaration);
        assert!(
            log.contains("Size of declared variable"),
            "{}: {}", declaration, log
        );
    }
}

#[test]
fn test_number_of_uniforms() {
    let mut resources = BuiltInResources::default();
    resources.MaxFragmentUniformVectors = 16;

    for declaration in [
        "uniform vec4 a[16];",
        "uniform float a[16]; uniform vec3 b[16];",
        "uniform mat4 a[4];",
        "struct S { vec3 a; float b; }; uniform S s[16];",
        "struct S { mat3 a; sampler2D b[3]; }; struct T { S s[5]; vec4 c; }; uniform T t;",
        // Neither a block nor a declaration without a name counts.
        "uniform vec4 a[16]; uniform B { vec4 c[16]; };",
        "uniform vec4 a[16]; uniform B { vec4 c[16]; } b;",
        "uniform vec4 a[16]; uniform struct S { vec4 c[16]; };",
    ] {
        let result = translate_webgl2(&format!("{declaration} void main() {{}}"), &resources);
        assert!(result.is_ok(), "{}: {:?}", declaration, result);
    }

    for declaration in [
        "uniform vec4 a[17];",
        "uniform vec4 a[16]; uniform float b;",
        "uniform vec4 a[16]; uniform sampler2D b;",
        "uniform vec4 a[8], b[9];",
        "struct S { vec3 a; float b; }; uniform S s[17];",
        "struct S { vec4 a; }; struct T { S s[4]; }; uniform T t[4]; uniform S s;",
    ] {
        let log = translate_webgl2(&format!("{declaration} void main() {{}}"), &resources)
            .expect_err(declaration);
        assert!(log.contains("too many uniforms"), "{}: {}", declaration, log);
    }
}

#[test]
fn test_many_declarations_in_one() {
    let resources = BuiltInResources::default();
    let translate = |source: &str| {
        translate_webgl2(
            &format!("uniform float u; out vec4 o; void main() {{ {source} }}"),
            &resources,
        )
        .unwrap()
    };

    assert_eq!(
        translate(
            "float a = u, b = a + 1.0;; { float c = b, d = c * 2.0; ; o.x = c + d; } \
             float e = b, f = e + 3.0; for (int i = 0; i < 2; i++) { float g = e, h = g; o.y += h; } \
             o.z = a + f;"
        ),
        translate(
            "float a = u; float b = a + 1.0; { float c = b; float d = c * 2.0; o.x = c + d; } \
             float e = b; float f = e + 3.0; for (int i = 0; i < 2; i++) { float g = e; float h = g; o.y += h; } \
             o.z = a + f;"
        ),
    );
}

#[test]
fn test_comma() {
    let resources = BuiltInResources::default();
    let translate = |expression: &str| {
        translate_webgl2(
            &format!(
                "uniform float u; out vec4 o; void main() {{ float a; o.x = ({expression}); }}"
            ),
            &resources,
        )
        .unwrap()
    };

    // Without a side effect the left side goes, with one it stays.
    assert_eq!(translate("u, u + 1.0, 2.0"), translate("2.0"));
    assert_eq!(translate("u, a = u, a"), translate("a = u, a"));
    let kept = translate("a = u, 2.0, a");
    assert!(kept.contains("2.0"), "{}", kept);
    assert!(kept.contains("_ua = _uu"), "{}", kept);
}

#[test]
fn test_size_of_a_parameter() {
    let translate = |fields: usize| {
        let mut resources = BuiltInResources::default();
        resources.MaxVariableSizeInBytes = 160;
        let source = format!(
            "struct S {{ vec4 a[{fields}]; }}; void f(out S s, float b) {{ s.a[0] = vec4(b); }} \
             void main() {{}}"
        );
        translate_webgl2(&source, &resources)
    };
    assert!(translate(10).is_ok(), "{:?}", translate(10));
    let log = translate(11).expect_err("a parameter that is too large");
    assert!(log.contains("Size of function parameter"), "{}", log);
}

#[test]
fn test_a_source_is_not_read_to_its_end() {
    let work = |limit: u64| {
        let mut resources = BuiltInResources::default();
        resources.MaxTranslationWork = limit;
        init();
        let compiler = ShaderValidator::for_webgl(0x8B30, Output::GlslCompat, &resources).unwrap();
        let source = format!(
            "void main() {{ {} }}",
            "gl_FragColor.x += 1.0; ".repeat(5_000)
        );
        let _ = compiler.compile(&[&source], CompileOptions::mozangle());
        compiler.translation_work()
    };
    let (all, first) = (work(0), work(1));
    assert!(first < all / 50, "{} of {}", first, all);
}

/// A constant |d| of 4,096 numbers, in structs in structs.
fn large_constant() -> String {
    let eight = |part: &str| vec![part; 8].join(", ");
    let fields = |of: &str| format!("{of} a, b, c, d, e, f, g, h;");
    format!(
        "struct A {{ {} }}; struct B {{ {} }}; struct C {{ {} }}; struct D {{ {} }}; \
         const A a = A({}); const B b = B({}); const C c = C({}); const D d = D({});",
        fields("float"),
        fields("A"),
        fields("B"),
        fields("C"),
        eight("1.0"),
        eight("a"),
        eight("b"),
        eight("c"),
    )
}

/// Structs in structs, D the outermost, each with |count| members.
fn nested_structs(count: usize) -> String {
    let mut source = String::new();
    for (name, member) in [("A", "float"), ("B", "A"), ("C", "B"), ("D", "C")] {
        let names: Vec<String> = (0..count).map(|i| format!("m{i}")).collect();
        source += &format!("struct {name} {{ {member} {}; }}; ", names.join(", "));
    }
    source
}

/// The work for a source, valid or not, and the log.
fn work_and_log(source: &str, limit: u64) -> (u64, String) {
    init();
    let mut resources = BuiltInResources::default();
    resources.MaxTranslationWork = limit;
    let compiler =
        ShaderValidator::for_webgl2(0x8B30, Output::Glsl330Core, &resources).unwrap();
    let source = format!("#version 300 es\nprecision highp float;\n{source}");
    let _ = compiler.compile(&[&source], CompileOptions::mozangle());
    (compiler.translation_work(), compiler.info_log())
}

/// The work that 100 more of |part| in the main function take.
fn work_of_100(before: &str, part: &str) -> u64 {
    let work = |count: usize| {
        let source = before.replace("@", &part.repeat(count));
        work_and_log(&source, 0).0
    };
    work(200) - work(100)
}

#[test]
fn test_searches_and_comparisons_count() {
    // A comparison of large constants.
    let work = work_of_100(&format!("{} void main() {{ @ }}", large_constant()), "d == d; ");
    assert!(work >= 100 * 4_096 / 8, "a comparison: {}", work);

    // The search for a member by its name, in a struct and in a block.
    let names: Vec<String> = (0..2_000).map(|i| format!("m{i}")).collect();
    let fields = format!("float {};", names.join(", "));
    for before in [
        format!("struct S {{ {fields} }}; void main() {{ S s; @ }}"),
        format!("uniform S {{ {fields} }} s; void main() {{ @ }}"),
    ] {
        let work = work_of_100(&before, "s.m1999; ");
        assert!(work >= 100 * 600, "a member: {}", work);
        let work = work_of_100(&before, "s.m0; ");
        assert!(work < 100 * 100, "the first member: {}", work);
    }

    // The place of a member in a constant, on top of the search for its name.
    let ones = vec!["1.0"; 2_000].join(", ");
    let work = work_of_100(
        &format!("struct S {{ {fields} }}; const S s = S({ones}); void main() {{ @ }}"),
        "s.m1999; ",
    );
    assert!(work >= 100 * 1_100, "a member of a constant: {}", work);

    // A long name, looked up in many scopes.
    let name = "n".repeat(1_000);
    let work = work_of_100(
        &format!(
            "uniform float {name}; void main() {{ {} @ {} }}",
            "{".repeat(200),
            "}".repeat(200)
        ),
        &format!("{name}; "),
    );
    assert!(work >= 100 * 200 * 1_000 / 64, "a long name: {}", work);

    // The precision of a type, looked up in many scopes.
    let scopes = format!("void main() {{ {} @ {} }}", "{".repeat(800), "}".repeat(800));
    let with_precision = work_of_100(&scopes, "highp int x; ");
    let work = work_of_100(&scopes, "int x; ");
    assert!(
        work >= with_precision + 100 * 50,
        "a precision: {}, {}",
        work,
        with_precision
    );

    // A long number.
    let work = work_of_100("void main() { @ }", &format!("1.{}; ", "0".repeat(1_000)));
    assert!(work >= 100 * 1_000 / 16, "a long number: {}", work);

    // Whether the arguments of a constructor are constant.
    let commas = |count: usize| {
        let source = format!(
            "struct S {{ {fields} }}; uniform float u; void main() {{ {}S({}, u){}; }}",
            "(u, ".repeat(count),
            vec!["1.0"; 1_999].join(", "),
            ")".repeat(count)
        );
        work_and_log(&source, 0).0
    };
    let work = commas(60) - commas(20);
    assert!(work >= 40 * 2_000 / 16, "constant arguments: {}", work);
}

#[test]
fn test_members_with_the_same_name() {
    let errors = |source: &str| {
        let (_, log) = work_and_log(source, 0);
        log.matches("duplicate field name").count()
    };
    for (fields, count) in [
        ("float a, b; vec2 c;", 0),
        ("float a, a;", 1),
        ("float a; vec2 a;", 1),
        ("float a, b, a; float a, b;", 3),
    ] {
        for source in [
            format!("struct S {{ {fields} }}; void main() {{}}"),
            format!("uniform S {{ {fields} }} s; void main() {{}}"),
            // Other lists have names of their own.
            format!("struct T {{ {fields} }} t; struct S {{ float a, b, c; }}; void main() {{}}"),
        ] {
            assert_eq!(errors(&source), count, "{}", source);
        }
    }
    let many = vec!["a"; 500].join(", ");
    let source = format!("struct S {{ float {many}; }}; void main() {{}}");
    assert_eq!(errors(&source), 499);
}

#[test]
fn test_types_in_types() {
    // What a struct contains is asked at each declaration, and collected only once.
    let source = format!("{} void main() {{ @ }}", nested_structs(16));
    let work = work_of_100(&source, "{ D d; } ");
    assert!(work < 100 * 200, "declarations: {}", work);

    // The names of functions hold the names of the types of all parameters.
    let limit = 100_000;
    for source in [
        format!("{} void f(D d) {{}} void main() {{}}", nested_structs(30)),
        format!(
            "{} void f(C c) {{}} void main() {{ C c; f({}); }}",
            nested_structs(16),
            vec!["c"; 1_000].join(", ")
        ),
    ] {
        let (work, log) = work_and_log(&source, limit);
        assert!(log.contains("too much work"), "{}", log);
        assert!(work <= 2 * limit, "{}", work);
    }

    // A struct that is nested too deep is not nested further, so the next ones are not too deep.
    let mut source = "struct S0 { float a; }; ".to_owned();
    for i in 1..12 {
        source += &format!("struct S{i} {{ S{} a; }}; ", i - 1);
    }
    let (_, log) = work_and_log(&(source + "void main() {}"), 0);
    assert_eq!(log.matches("maximum allowed nesting level").count(), 2, "{}", log);
}

/// Sources whose work is in different parts of the translation.
fn long_sources() -> [String; 5] {
    let many = |count: usize, part: &str| part.repeat(count);
    let functions: String = (0..100)
        .map(|i| format!("void f{i}(out S s) {{ s.a.x = 1.0; }} "))
        .collect();
    let calls: String = (0..100).map(|i| format!("f{i}(s); ")).collect();
    let fields: String = (0..50).map(|i| format!("vec4 b{i}; ")).collect();
    [
        format!(
            "{} void main() {{ {} }}",
            large_constant(),
            many(500, "d == d; ")
        ),
        format!("void main() {{ float a; {} }}", many(5_000, "a += 1.0; ")),
        format!("void main() {{ float a; a = {} 1.0; }}", many(200, "a + ")),
        format!(
            "struct S {{ vec4 a; {fields} }}; {functions} out vec4 o; \
             void main() {{ S s; {calls} o = s.a; }}"
        ),
        format!(
            "uniform float u[10]; out vec4 o; void main() {{ {} }}",
            many(1_000, "o.x += u[int(o.y)]; ")
        ),
    ]
}

#[test]
fn test_the_limit_for_the_work() {
    const FRAGMENT_SHADER: u32 = 0x8B30;
    init();

    for source in long_sources() {
        let source = format!("#version 300 es\nprecision highp float;\n{source}");
        let start = &source[..source.len().min(120)];
        let translate = |limit: u64| {
            let mut resources = BuiltInResources::default();
            resources.MaxTranslationWork = limit;
            let compiler =
                ShaderValidator::for_webgl2(FRAGMENT_SHADER, Output::Glsl330Core, &resources)
                    .unwrap();
            let mut options = CompileOptions::mozangle();
            options.set_initializeUninitializedLocals(1);
            options.set_initOutputVariables(1);
            let result = compiler.compile(&[&source], options);
            // A compiler can be used again, and counts from the start.
            let work = compiler.translation_work();
            assert_eq!(compiler.compile(&[&source], options), result, "{}", start);
            assert_eq!(compiler.translation_work(), work, "{}", start);
            (
                result.is_ok(),
                compiler.object_code(),
                compiler.info_log(),
                work,
            )
        };

        let (is_valid, text, log, work) = translate(0);
        assert!(is_valid, "{}: {}", start, log);
        assert!(work > 1_000, "{}: {}", start, work);

        // The whole of its work is allowed, and one step less is not.
        assert_eq!(translate(work), (true, text, log, work), "{}", start);
        // Wherever it ends, there is one line in the log and no text.
        for limit in (1..40).map(|part| work * part / 40).chain([1, work - 1]) {
            let (is_valid, text, log, used) = translate(limit);
            assert!(!is_valid, "{}: {} of {}", start, limit, work);
            assert_eq!(text, "", "{}: {} of {}", start, limit, work);
            assert!(
                log.contains("too much work") && log.lines().count() == 1,
                "{}: {} of {}: {}",
                start,
                limit,
                work,
                log
            );
            // It ends soon: at the next token, node or pass.
            assert!(
                used > limit && used <= limit + work / 4,
                "{}: {} of {}, {}",
                start,
                limit,
                work,
                used
            );
        }
    }
}
