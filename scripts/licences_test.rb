# frozen_string_literal: true

require 'minitest/autorun'
require 'fileutils'
require 'tmpdir'
require_relative 'licences'

class LicencesTest < Minitest::Test
  def setup
    @root = Dir.mktmpdir
  end

  def teardown
    FileUtils.remove_entry(@root)
  end

  def crate(name, files, licence: 'MIT', repository: "https://example.com/#{name}")
    dir = File.join(@root, name)
    FileUtils.mkdir_p(dir)
    files.each do |file, text|
      FileUtils.mkdir_p(File.dirname(File.join(dir, file)))
      File.write(File.join(dir, file), text)
    end
    Licences::Crate.new(name, '1.0.0', licence, repository, dir)
  end

  def package(name, source: 'registry')
    { 'id' => name, 'name' => name, 'version' => '1.0.0', 'license' => 'MIT', 'source' => source,
      'repository' => nil, 'manifest_path' => "/crates/#{name}/Cargo.toml" }
  end

  def node(name, **deps)
    list = deps.map { |dep, kind| { 'pkg' => dep.to_s, 'dep_kinds' => [{ 'kind' => kind }] } }
    { 'id' => name, 'deps' => list }
  end

  def test_only_what_is_linked_into_the_app_ships
    metadata = {
      'packages' => [package('app', source: nil), package('used'), package('deeper'),
                     package('builder'), package('tester')],
      'resolve' => { 'nodes' => [node('app', used: nil, builder: 'build', tester: 'dev'),
                                 node('used', deeper: nil), node('deeper'), node('builder'),
                                 node('tester')] }
    }

    assert_equal %w[deeper used], Licences.shipped(metadata, 'app').map(&:name)
  end

  def test_what_two_programs_share_is_named_once
    metadata = {
      'packages' => [package('app', source: nil), package('command', source: nil),
                     package('shared'), package('own')],
      'resolve' => { 'nodes' => [node('app', shared: nil), node('command', shared: nil, own: nil),
                                 node('shared'), node('own')] }
    }

    assert_equal %w[own shared], Licences.shipped(metadata, 'app', 'command').map(&:name)
  end

  def test_a_library_gives_its_own_files
    own = crate('a', { 'LICENSE-MIT' => 'mit', 'Apache-LICENSE' => 'apache', 'licenses/BSD' => 'bsd',
                       'src/license.rs' => 'code', 'README.md' => 'read me' })

    assert_equal %w[apache mit bsd], Licences.texts(own, [own])
  end

  def test_a_library_with_no_file_borrows_from_its_repository
    full = crate('full', { 'LICENSE' => 'text' }, repository: 'https://example.com/both')
    bare = crate('bare', {}, repository: 'https://example.com/both')

    assert_equal ['text'], Licences.texts(bare, [full, bare])
  end

  def test_a_licence_kept_here_covers_a_library_that_publishes_none
    bare = crate('bare', {}, licence: 'MPL-2.0')

    assert_match(/\AMozilla Public License Version 2\.0/, Licences.texts(bare, [bare]).first)
  end

  def test_a_library_with_no_text_anywhere_stops_the_build
    bare = crate('bare', {}, licence: 'Unheard-1.0')

    error = assert_raises(RuntimeError) { Licences.texts(bare, [bare]) }

    assert_includes error.message, 'bare 1.0.0'
  end

  def test_each_text_is_written_once
    first = crate('first', { 'LICENSE' => "The same\ntext\n" })
    second = crate('second', { 'LICENSE' => 'The same text' })

    report = Licences.report([first, second])

    assert_equal 1, report.scan(/^The same$/).size
    assert_includes report, 'Used by: first 1.0.0, second 1.0.0'
    assert_includes report, 'https://crates.io/crates/second/1.0.0'
  end
end
