# frozen_string_literal: true

# The rules a pull request has to meet, kept apart from Danger so that they can be tested.
module PrRules
  TYPES = %w[build chore ci docs feat fix perf refactor revert style test].freeze
  TITLE = /\A(?:#{TYPES.join('|')})(?:\([a-z0-9.-]+\))?!?: \S/
  ISSUE_LINK = /^(?:closes|fixes|resolves) #\d+/i
  # Views and the text they show: a change here may be a change of the interface.
  SCREEN_FILE = %r{\Aapps/macos/(?:Sources/.*View\.swift|Resources/Localizable\.xcstrings)\z}

  Result = Struct.new(:errors, :warnings)

  def self.check(title:, body:, files:)
    errors = []
    unless title.match?(TITLE)
      errors << 'The title must follow Conventional Commits, for example `fix: keep the body byte for byte`.'
    end
    errors << 'Link the issue with `Closes #N` at the start of a line.' unless body.match?(ISSUE_LINK)

    boxes = body.scan(/^\s*[-*] \[([ xX])\]/).flatten
    if boxes.empty? || boxes.include?(' ')
      errors << 'Keep the checklist of the template and tick every item, saying why when one does not apply.'
    end

    Result.new(errors, screen_warnings(files))
  end

  def self.screen_warnings(files)
    return [] if files.none? { |file| file.match?(SCREEN_FILE) }
    return [] if files.any? { |file| file.start_with?('design/') }

    ['A screen or its text changed. If the interface changed, update `design/` too.']
  end
end
