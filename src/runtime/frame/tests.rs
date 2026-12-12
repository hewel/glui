use super::*;
use crate::protocol::schema::{DECIDE, FOCUS, LISTEN, REMOVE, SCROLL_INTO_VIEW, SCROLL_TO};

const FUEL: u64 = 5_000_000;

fn runtime(body: &str, fuel: u64) -> Runtime {
    Runtime::new(
        &format!(
            "globalThis.blitzTurn = function (kind, id, value, synchronous, words) {{ {body} }};"
        ),
        fuel,
    )
    .unwrap()
}

fn packet(ops: u32, string_count: u32, data: &[u32], table: &str) -> String {
    let used = HEADER_WORDS + data.len();
    let mut words = vec![VERSION, ops, used as u32, string_count];
    words.extend_from_slice(data);
    format!("words.set({words:?}); return [{used}, {table}];")
}

fn reject(frames: &mut Frames, runtime: &mut Runtime, timed: bool, reason: &str) {
    let roots_before = runtime.vm.live_host_root_count();
    let error = frames
        .call(runtime, Request::Mount, timed)
        .and_then(|result| result.decode().map(drop))
        .err()
        .expect("accepted invalid frame");
    let error = format!("{error:#}");
    assert!(error.contains(reason), "expected {reason:?}, got {error:?}");
    assert!(!error.contains("private-payload"));
    assert_eq!(runtime.vm.live_host_root_count(), roots_before);
}

#[test]
fn accepts_full_and_empty_frames_detaches_and_zeroes_reuse() -> Result<()> {
    let mut frames = Frames::new(HEADER_WORDS + 3);
    let mut vm = runtime(
        &format!(
            "const old = globalThis.oldFrame;
             if (old !== undefined && (old.length !== 0 || old.buffer.byteLength !== 0 || old[4] !== undefined)) {{
               throw new Error('old view still accessible');
             }}
             if (words[4] !== 0) throw new Error('dirty recycled buffer');
             globalThis.oldFrame = words;
             if (kind === 'mount') {{
                 {}
             }}
             {}",
            packet(1, 1, &[TEXT, 1, 0], "['first']"),
            packet(0, 0, &[], "[]"),
        ),
        FUEL,
    );
    let roots = vm.vm.live_host_root_count();
    let result = frames.call(&mut vm, Request::Mount, false)?;
    assert_eq!(result.decode()?, [Op::Text(1, Cow::Borrowed("first"))]);
    assert_eq!(result.frame.used_elems(), frames.capacity);
    assert_eq!(result.vm().live_host_root_count(), roots + 1);
    assert_eq!(frames.pool.idle_count(), 0);
    drop(result);
    assert_eq!(vm.vm.live_host_root_count(), roots);
    vm.vm.collect_major()?;
    let result = frames.call(&mut vm, Request::Dispose, false)?;
    assert!(result.decode()?.is_empty());
    assert_eq!(result.frame.used_elems(), HEADER_WORDS);
    drop(result);
    assert_eq!(vm.vm.live_host_root_count(), roots);
    assert_eq!(frames.pool.allocation_count(), 1);
    assert_eq!(frames.pool.recycle_count(), 1);
    assert_eq!(frames.pool.idle_count(), 1);
    Ok(())
}

#[test]
fn retains_published_storage_until_the_last_reader_releases_it() -> Result<()> {
    let mut runtime = runtime("", FUEL);
    let vm = &mut runtime.vm;
    let pool = FrameBufferPool::new(FRAME_ROOTS, 1);
    let first = pool.acquire_writer(vm, TypedArrayKind::Uint32, 4, true)?;
    let published = pool.publish(vm, first, 4)?;
    let retained = published.clone();
    drop(published);
    assert_eq!(pool.idle_count(), 0);
    let second = pool.acquire_writer(vm, TypedArrayKind::Uint32, 4, true)?;
    assert_eq!(pool.allocation_count(), 2);
    assert_eq!(retained.as_bytes(), &[0; 16]);
    drop(retained);
    assert_eq!(pool.idle_count(), 1);
    second.abort(vm);
    Ok(())
}

#[test]
fn keeps_null_distinct_from_zero_and_from_maximum_logical_id() -> Result<()> {
    let mut frames = Frames::default();
    let mut vm = runtime(
        &packet(
            8,
            6,
            &[
                EL,
                u32::MAX,
                FLAG,
                TEXT,
                1,
                1,
                SET_TEXT,
                1,
                2,
                ATTR,
                u32::MAX,
                FLAG | 3,
                4,
                ATTR,
                u32::MAX,
                FLAG | 5,
                NULL_STRING,
                INSERT,
                0,
                1,
                u32::MAX,
                INSERT | FLAG,
                0,
                1,
                0,
                REMOVE,
                u32::MAX,
            ],
            "['x-frame', '', '混排é🚀', 'data-test', '', 'data-test']",
        ),
        FUEL,
    );
    let result = frames.call(&mut vm, Request::Mount, false)?;
    assert_eq!(
        result.decode()?,
        [
            Op::Element(u32::MAX, "x-frame".into()),
            Op::Text(1, "".into()),
            Op::SetText(1, "混排é🚀".into()),
            Op::Attr(u32::MAX, "data-test".into(), Some("".into())),
            Op::Attr(u32::MAX, "data-test".into(), None),
            Op::Insert(0, 1, Some(u32::MAX)),
            Op::Insert(0, 1, None),
            Op::Remove(u32::MAX),
        ]
    );
    Ok(())
}

#[test]
fn decodes_native_commands_without_reserving_operand_bits() -> Result<()> {
    let mut frames = Frames::default();
    let mut vm = runtime(
        &packet(
            7,
            3,
            &[
                PROP,
                1,
                0,
                1,
                PROP,
                1,
                2,
                NULL_STRING,
                SCROLL_TO,
                1,
                u32::MAX,
                0,
                FOCUS,
                1,
                SCROLL_INTO_VIEW,
                1,
                LISTEN,
                1,
                u32::MAX,
                DECIDE,
                1,
                FLAG,
            ],
            "['value', '', 'checked']",
        ),
        FUEL,
    );
    let result = frames.call(&mut vm, Request::Mount, false)?;
    assert_eq!(
        result.decode()?,
        [
            Op::Prop(1, "value".into(), Some("".into())),
            Op::Prop(1, "checked".into(), None),
            Op::ScrollTo(1, u32::MAX, 0),
            Op::Focus(1),
            Op::ScrollIntoView(1),
            Op::Listen(1, u32::MAX),
            Op::Decide(1, FLAG),
        ]
    );
    Ok(())
}

#[test]
fn passes_primitive_request_and_checks_timing_envelope() -> Result<()> {
    let mut frames = Frames::new(HEADER_WORDS + 3);
    let mut vm = runtime(
        &format!(
            "if (kind !== 'input' || id !== 4294967295 || synchronous !== undefined) throw 0;
             words.set([{VERSION}, 1, 7, 1, {SET_TEXT}, id, 0]);
             return [[7, [value]], 1.25, 0.125];"
        ),
        FUEL,
    );
    let event = crate::Event::Input("你好🚀".into());
    let result = frames.call(&mut vm, Request::Event(u32::MAX, &event), true)?;
    assert_eq!(result.decode()?, [Op::SetText(u32::MAX, "你好🚀".into())]);
    assert_eq!(&result.timings[2..], &[1_250_000, 125_000]);
    for (body, reason) in [
        ("return [[], 1];", "timing envelope length"),
        ("return [[], , 1];", "frame timing"),
        (
            "return [[], 1, -0.0000001];",
            "invalid frame timing duration",
        ),
        ("return [[], Infinity, 0];", "invalid frame timing duration"),
    ] {
        reject(&mut frames, &mut runtime(body, FUEL), true, reason);
    }
    Ok(())
}

#[test]
fn rejects_invalid_words_header_and_string_slots() {
    let mut frames = Frames::new(32);
    let bad_header = format!("words.set([{}, 0, 4, 0]); return [4, []];", VERSION - 1);
    let bad_used = format!("words.set([{VERSION}, 0, 5, 0]); return [4, []];");
    for (body, reason) in [
        (bad_header, "version mismatch"),
        (bad_used, "used word count mismatch"),
        (
            packet(MAX_OPS as u32 + 1, 0, &[], "[]"),
            "operation count exceeds limit",
        ),
        (packet(0, 0, &[0], "[]"), "word count inconsistent"),
        (
            packet(0, 1, &[], "['private-payload']"),
            "string count inconsistent",
        ),
        (packet(1, 0, &[REMOVE, 1, 0], "[]"), "trailing frame words"),
        (packet(1, 0, &[TEXT, 1], "[]"), "operation 0: truncated"),
        (
            packet(1, 0, &[FLAG | REMOVE, 1], "[]"),
            "operation 0: unknown opcode",
        ),
        (
            packet(1, 0, &[INSERT | FLAG, 0, 1, 2], "[]"),
            "operation 0: nonzero append",
        ),
        (
            packet(1, 0, &[EL, 1, FLAG - 1], "[]"),
            "name index out of bounds",
        ),
        (
            packet(1, 1, &[TEXT, 1, 1], "['private-payload']"),
            "index out of bounds",
        ),
        (
            packet(1, 1, &[SET_TEXT, 1, NULL_STRING], "['private-payload']"),
            "index out of bounds",
        ),
        (
            packet(1, 2, &[ATTR, 1, FLAG | 1, 0], "['value', 'data-test']"),
            "out-of-order",
        ),
        (
            packet(1, 2, &[ATTR, 1, FLAG, 0], "['data-test', 'value']"),
            "out-of-order",
        ),
        (
            packet(1, 1, &[PROP, 1, FLAG, NULL_STRING], "['value']"),
            "field 2: frame string index out of bounds",
        ),
        (
            packet(1, 1, &[PROP, 1, 0, 0], "['value']"),
            "field 3: out-of-order",
        ),
        (
            packet(1, 1, &[PROP, 1, 0, NULL_STRING], "['invalid name']"),
            "field 2: invalid name",
        ),
        (
            packet(1, 0, &[SCROLL_TO, 1, 0], "[]"),
            "operation 0: truncated",
        ),
        (
            packet(1, 1, &[REMOVE, 1], "['private-payload']"),
            "unused frame string table",
        ),
        (
            packet(1, 1, &[TEXT, 1, 0], "[]"),
            "frame string table length",
        ),
        (
            packet(1, 0, &[REMOVE, 1], "{length: 0}"),
            "expected frame string table array",
        ),
        (
            packet(1, 1, &[TEXT, 1, 0], "[undefined]"),
            "expected string",
        ),
        (packet(1, 1, &[TEXT, 1, 0], "[null]"), "expected string"),
        (packet(1, 1, &[TEXT, 1, 0], "[7]"), "expected string"),
        (
            packet(1, 1, &[TEXT, 1, 0], "['\\ud800']"),
            "unpaired UTF-16 surrogate",
        ),
    ] {
        reject(&mut frames, &mut runtime(&body, FUEL), false, reason);
        assert_eq!(frames.pool.idle_count(), 1);
    }
    assert_eq!(frames.pool.allocation_count(), 1);
}

#[test]
fn rejects_large_strings_and_total_utf8_bytes() {
    let mut frames = Frames::new(32);
    let single = packet(1, 1, &[TEXT, 1, 0], "['é'.repeat(524289)]");
    reject(
        &mut frames,
        &mut runtime(&single, FUEL),
        false,
        "string byte limit exceeded",
    );
    let data: Vec<_> = (0..9).flat_map(|index| [TEXT, 1, index]).collect();
    let total = format!(
        "const text = 'a'.repeat(1048576); {}",
        packet(
            9,
            9,
            &data,
            "[text,text,text,text,text,text,text,text,text]"
        )
    );
    reject(
        &mut frames,
        &mut runtime(&total, FUEL),
        false,
        "operation 8: field 2: string byte limit exceeded",
    );
}

#[test]
fn invalid_capacity_never_acquires_a_buffer_or_calls_guest() {
    for capacity in [0, HEADER_WORDS - 1, MAX_WORDS + 1, usize::MAX] {
        let mut frames = Frames::new(capacity);
        reject(
            &mut frames,
            &mut runtime("throw 0;", FUEL),
            false,
            "invalid frame capacity",
        );
        assert_eq!(frames.pool.allocation_count(), 0);
    }
}

#[test]
fn aborts_failed_dispatches_without_accumulating_roots_or_storage() {
    let mut frames = Frames::new(7);
    for (body, fuel, reason) in [
        (
            "words[4] = 77; return [8, []];",
            FUEL,
            "invalid used frame word count",
        ),
        ("return [3, []];", FUEL, "invalid used frame word count"),
        ("return [0, []];", FUEL, "invalid used frame word count"),
        ("return [4.5, []];", FUEL, "invalid used frame word count"),
        ("return ['4', []];", FUEL, "invalid used frame word count"),
        ("return [4];", FUEL, "invalid frame result length"),
        (
            "words[4] = 77; throw new Error('private-payload');",
            FUEL,
            "dispatch",
        ),
        ("words[4] = 77; for (;;) {}", 100, "fuel exhausted"),
    ] {
        reject(&mut frames, &mut runtime(body, fuel), false, reason);
        assert_eq!(frames.pool.idle_count(), 1);
    }
    assert_eq!(frames.pool.allocation_count(), 1);
    assert_eq!(frames.pool.recycle_count(), 7);
}

#[test]
fn rejects_guest_detached_buffer_and_cleans_up_failed_publication() -> Result<()> {
    let mut frames = Frames::new(4);
    let mut bad = runtime("words.buffer.transfer(); return [4, []];", FUEL);
    reject(&mut frames, &mut bad, false, "publishing frame");
    assert_eq!(frames.pool.idle_count(), 0);
    drop(bad);
    let mut good = runtime(&packet(0, 0, &[], "[]"), FUEL);
    assert!(
        frames
            .call(&mut good, Request::Mount, false)?
            .decode()?
            .is_empty()
    );
    assert_eq!(frames.pool.idle_count(), 1);
    Ok(())
}
