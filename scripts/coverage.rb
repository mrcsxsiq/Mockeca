# frozen_string_literal: true

# How much of the code the tests run, written as the comment of a pull request:
#
#   ruby scripts/coverage.rb <folder with rust.lcov, swift.json and changes.diff>

require 'json'

# Reads the reports of the test jobs. Lines are { path => { number => times run } }, and only those
# that can run are there.
module Coverage
  MINIMUM = 80
  PARTS = { 'Engine (Rust)' => 'crates/', 'App (Swift)' => 'apps/' }.freeze
  # Tests and generated code are not what is measured.
  LEFT_OUT = %r{\A(?:crates/[^/]+/tests/|apps/macos/(?:Tests|Generated)/)}
  # Files listed with lines that no test runs.
  SHOWN = 30

  # The path in the repository of a file of a runner.
  def self.relative(path)
    path[%r{(?:\A|/)((?:crates|apps)/.*)\z}, 1]
  end

  def self.add(lines, path, number, count)
    return if path.nil? || path.match?(LEFT_OUT)

    file = (lines[path] ||= {})
    file[number] = [file.fetch(number, 0), count].max
  end

  # The report of cargo-llvm-cov.
  def self.lcov(text)
    path = nil
    text.each_line(chomp: true).with_object({}) do |row, lines|
      if row.start_with?('SF:')
        path = relative(row.delete_prefix('SF:'))
      elsif row.start_with?('DA:')
        number, count = row.delete_prefix('DA:').split(',').first(2).map(&:to_i)
        add(lines, path, number, count)
      end
    end
  end

  # The report of `xcrun xccov view --archive --json`.
  def self.xccov(report)
    report.each_with_object({}) do |(file, rows), lines|
      path = relative(file)
      rows.each { |row| add(lines, path, row['line'], row['executionCount'].to_i) if row['isExecutable'] }
    end
  end

  # The numbers of the lines a `git diff --unified=0` adds, by path.
  def self.added(diff)
    path = nil
    diff.each_line(chomp: true).with_object({}) do |row, added|
      if row.start_with?('+++ b/', '+++ /dev/null')
        path = row[%r{\A\+\+\+ b/(.*)\z}, 1]
      elsif path && (hunk = row.match(/\A@@ -\S+ \+(\d+)(?:,(\d+))? @@/))
        first = hunk[1].to_i
        (added[path] ||= []).concat((first...(first + (hunk[2] || '1').to_i)).to_a)
      end
    end
  end

  # [lines run, lines that can run]
  def self.count(lines)
    counts = lines.values.flat_map(&:values)
    [counts.count(&:positive?), counts.size]
  end

  # Rounded down, so that 79.9% does not read as the minimum.
  def self.percent(covered, total)
    covered * 100 / total
  end

  def self.share(covered, total)
    "#{percent(covered, total)}% (#{covered} of #{total})"
  end

  # "3-5, 9" for [3, 4, 5, 9].
  def self.ranges(numbers)
    numbers.sort.chunk_while { |a, b| b == a + 1 }
           .map { |run| run.size == 1 ? run.first.to_s : "#{run.first}-#{run.last}" }
           .join(', ')
  end

  def self.markdown(lines:, added:, commit:)
    changed = changed_lines(lines, added)
    rows = [new_code_row(changed), *part_rows(lines)]
    ["## Coverage · `#{commit[0, 7]}`", '', '| | Lines covered | Minimum | |', '| --- | --- | --- | --- |',
     *rows, *missed(changed)].join("\n") << "\n"
  end

  # The lines that were added and can run.
  def self.changed_lines(lines, added)
    added.each_with_object({}) do |(path, numbers), changed|
      counts = lines.fetch(path, {}).slice(*numbers)
      changed[path] = counts unless counts.empty?
    end
  end

  def self.new_code_row(changed)
    covered, total = count(changed)
    return "| **New code** | no lines to cover | #{MINIMUM}% | ✅ |" if total.zero?

    verdict = percent(covered, total) >= MINIMUM ? '✅ meets it' : '❌ below it'
    "| **New code** | #{share(covered, total)} | #{MINIMUM}% | #{verdict} |"
  end

  def self.part_rows(lines)
    parts = PARTS.filter_map do |name, folder|
      covered, total = count(lines.select { |path, _| path.start_with?(folder) })
      "| #{name} | #{share(covered, total)} | | |" unless total.zero?
    end
    covered, total = count(lines)
    parts << "| Repository | #{share(covered, total)} | | |" unless total.zero?
    parts
  end

  # The new lines that no test runs, folded away.
  def self.missed(changed)
    files = changed.filter_map do |path, counts|
      numbers = counts.reject { |_, times| times.positive? }.keys
      "- `#{path}`: #{ranges(numbers)}" unless numbers.empty?
    end
    return [] if files.empty?

    more = files.size > SHOWN ? ["- and #{files.size - SHOWN} more files"] : []
    ['', '<details><summary>New lines that no test runs</summary>', '', *files.first(SHOWN), *more, '',
     '</details>']
  end

  # The comment for the reports in a folder. A missing report leaves its part out.
  def self.from(folder, commit:)
    read = ->(name) { File.exist?(File.join(folder, name)) ? File.read(File.join(folder, name)) : nil }
    lines = lcov(read.call('rust.lcov').to_s).merge(xccov(JSON.parse(read.call('swift.json') || '{}')))
    markdown(lines: lines, added: added(read.call('changes.diff').to_s), commit: commit)
  end
end

puts Coverage.from(ARGV.fetch(0), commit: ENV.fetch('COMMIT')) if $PROGRAM_NAME == __FILE__
