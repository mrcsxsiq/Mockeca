# frozen_string_literal: true

require 'minitest/autorun'
require 'tmpdir'
require_relative 'coverage'

class CoverageTest < Minitest::Test
  LCOV = <<~REPORT
    SF:/home/runner/work/Mockeca/Mockeca/crates/core/src/rules.rs
    DA:1,4
    DA:2,0
    DA:3,0
    end_of_record
    SF:/home/runner/work/Mockeca/Mockeca/crates/core/tests/rules.rs
    DA:1,1
    end_of_record
  REPORT

  XCCOV = {
    '/private/tmp/work/Mockeca/Mockeca/apps/macos/Sources/Model.swift' => [
      { 'line' => 1, 'isExecutable' => false },
      { 'line' => 2, 'isExecutable' => true, 'executionCount' => 3 }
    ],
    '/private/tmp/work/Mockeca/Mockeca/apps/macos/Generated/ffi.swift' => [
      { 'line' => 1, 'isExecutable' => true, 'executionCount' => 0 }
    ]
  }.freeze

  DIFF = <<~CHANGES
    diff --git a/crates/core/src/rules.rs b/crates/core/src/rules.rs
    --- a/crates/core/src/rules.rs
    +++ b/crates/core/src/rules.rs
    @@ -0,0 +1,3 @@
    +one
    +++ not a header
    +three
    diff --git a/old.rs b/old.rs
    --- a/old.rs
    +++ /dev/null
    @@ -1 +0,0 @@
    -gone
    diff --git a/README.md b/README.md
    --- a/README.md
    +++ b/README.md
    @@ -4 +4 @@
    -a
    +b
    @@ -9,2 +8,0 @@
    -c
    -d
  CHANGES

  def test_reads_the_engine_report_without_its_tests
    assert_equal({ 'crates/core/src/rules.rs' => { 1 => 4, 2 => 0, 3 => 0 } }, Coverage.lcov(LCOV))
  end

  def test_reads_the_app_report_without_generated_code
    assert_equal({ 'apps/macos/Sources/Model.swift' => { 2 => 3 } }, Coverage.xccov(XCCOV))
  end

  def test_reads_the_added_lines
    assert_equal({ 'crates/core/src/rules.rs' => [1, 2, 3], 'README.md' => [4] }, Coverage.added(DIFF))
  end

  def test_says_when_the_new_code_is_below_the_minimum
    comment = comment_for(LCOV, DIFF)

    assert_includes comment, '## Coverage · `abcdef1`'
    assert_includes comment, '| **New code** | 33% (1 of 3) | 80% | ❌ below it |'
    assert_includes comment, '| Engine (Rust) | 33% (1 of 3) | | |'
    assert_includes comment, '| App (Swift) | 100% (1 of 1) | | |'
    assert_includes comment, '| Repository | 50% (2 of 4) | | |'
    assert_includes comment, '- `crates/core/src/rules.rs`: 2-3'
  end

  def test_says_when_it_meets_it
    comment = comment_for(LCOV.gsub(/,0$/, ',1'), DIFF)

    assert_includes comment, '| **New code** | 100% (3 of 3) | 80% | ✅ meets it |'
    refute_includes comment, 'no test runs'
  end

  def test_a_change_with_nothing_to_run_has_nothing_to_cover
    assert_includes comment_for(LCOV, ''), '| **New code** | no lines to cover | 80% | ✅ |'
  end

  def test_rounds_down
    assert_equal '79% (799 of 1000)', Coverage.share(799, 1000)
  end

  def test_writes_ranges
    assert_equal '3-5, 9', Coverage.ranges([9, 4, 3, 5])
  end

  def test_a_missing_report_leaves_its_part_out
    Dir.mktmpdir do |folder|
      File.write(File.join(folder, 'rust.lcov'), LCOV)

      refute_includes Coverage.from(folder, commit: 'abcdef12'), 'App (Swift)'
    end
  end

  def comment_for(lcov, diff)
    Dir.mktmpdir do |folder|
      File.write(File.join(folder, 'rust.lcov'), lcov)
      File.write(File.join(folder, 'swift.json'), JSON.generate(XCCOV))
      File.write(File.join(folder, 'changes.diff'), diff)
      Coverage.from(folder, commit: 'abcdef12')
    end
  end
end
