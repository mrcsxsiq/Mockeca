# frozen_string_literal: true

# Writes the notices of the libraries that ship inside the app, from what Cargo already has on disk.
# Usage: ruby scripts/licences.rb >FILE

require 'json'
require 'open3'

module Licences
  FILES = /licen[cs]e|copying|copyright|notice/i
  # Texts for the libraries that publish none, each named after its licence.
  FALLBACK = File.join(__dir__, 'licences')

  HEADER = <<~TEXT
    Third-party software in Mockeca

    Mockeca is licensed under GPL-3.0-only, in LICENSE.txt. The app also includes the software
    below, each under its own licence. The source of each library, at the version used, is at
    the address next to it. The app includes the Rust standard library too, Copyright (c) The
    Rust Project Contributors, under MIT OR Apache-2.0.

  TEXT

  Crate = Struct.new(:name, :version, :licence, :repository, :dir) do
    def label
      "#{name} #{version}"
    end
  end

  # The third-party libraries linked into +roots+: their normal dependencies, all the way down.
  def self.shipped(metadata, *roots)
    packages = metadata['packages'].to_h { |package| [package['id'], package] }
    nodes = metadata['resolve']['nodes'].to_h { |node| [node['id'], node] }
    first = roots.map { |root| packages.values.find { |package| package['name'] == root }.fetch('id') }
    # A package with no source is one of this repository.
    reachable(nodes, first).map { |id| packages[id] }
                           .select { |package| package['source'] }
                           .map { |package| crate(package) }
                           .sort_by(&:label)
  end

  # Build and test dependencies do not end up in the app.
  def self.reachable(nodes, first)
    seen = []
    queue = first.dup
    until queue.empty?
      id = queue.shift
      next if seen.include?(id)

      seen << id
      nodes[id]['deps'].each do |dep|
        queue << dep['pkg'] if dep['dep_kinds'].any? { |kind| kind['kind'].nil? }
      end
    end
    seen
  end

  def self.crate(package)
    Crate.new(package['name'], package['version'], package['license'], package['repository'],
              File.dirname(package['manifest_path']))
  end

  # The licence files of a library; those of another library of its repository when it has none,
  # or the text kept here for its licence.
  def self.texts(crate, crates)
    own = read(crate.dir)
    return own unless own.empty?

    siblings = crates.select { |other| crate.repository && other.repository == crate.repository }
    borrowed = siblings.map { |other| read(other.dir) }.find { |found| !found.empty? }
    return borrowed if borrowed

    kept = File.join(FALLBACK, "#{crate.licence}.txt")
    raise "#{crate.label} (#{crate.licence}) has no licence text: add it to #{FALLBACK}" unless File.file?(kept)

    [File.read(kept, encoding: 'UTF-8')]
  end

  # The files, and those in the folders, whose name says they are about the licence.
  def self.read(dir)
    named = Dir.children(dir).grep(FILES).sort.map { |name| File.join(dir, name) }
    files = named.flat_map do |path|
      File.directory?(path) ? Dir.children(path).sort.map { |name| File.join(path, name) } : [path]
    end
    files.select { |path| File.file?(path) && !path.end_with?('.rs') }
         .map { |path| File.read(path, encoding: 'UTF-8').scrub }
  end

  def self.report(crates)
    out = HEADER.dup
    crates.each do |crate|
      out << "#{crate.label} (#{crate.licence}) https://crates.io/crates/#{crate.name}/#{crate.version}\n"
    end
    grouped(crates).each do |text, names|
      rule = '-' * 80
      out << "\n#{rule}\nUsed by: #{names.uniq.join(', ')}\n#{rule}\n\n#{text.strip}\n"
    end
    out
  end

  # Each text once, with the libraries that use it: most of them are the same two licences.
  def self.grouped(crates)
    groups = {}
    crates.each do |crate|
      texts(crate, crates).each do |text|
        (groups[text.split.join(' ')] ||= [text, []]).last << crate.label
      end
    end
    groups.values
  end
end

if $PROGRAM_NAME == __FILE__
  out, status = Open3.capture2('cargo', 'metadata', '--format-version', '1', '--locked',
                               '--filter-platform', 'aarch64-apple-darwin')
  abort 'cargo metadata failed' unless status.success?

  # The engine of the app, and the command that ships inside it.
  puts Licences.report(Licences.shipped(JSON.parse(out), 'mockeca-ffi', 'mockeca-cli'))
end
