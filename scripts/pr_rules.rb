# frozen_string_literal: true

# The rules a pull request has to meet, kept apart from Danger so that they can be tested.
module PrRules
  TYPES = %w[build chore ci docs feat fix perf refactor revert style test].freeze
  TITLE = /\A(?:#{TYPES.join('|')})(?:\([a-z0-9.-]+\))?!?: \S/
  ISSUE_LINK = /^(?:closes|fixes|resolves) #\d+/i
  # Views and the text they show: a change here may be a change of the interface.
  SCREEN_FILE = %r{\Aapps/macos/(?:Sources/.*View\.swift|Resources/Localizable\.xcstrings)\z}

  # The only branches of this repository that go into `main`.
  TO_MAIN = %r{\A(?:release|hotfix)/}

  Result = Struct.new(:errors, :warnings)

  # +base+ and +head+ are branch names; +own+ is false when the head branch is in a fork.
  def self.check(title:, body:, files:, base:, head:, own:)
    errors = []
    unless title.match?(TITLE)
      errors << 'The title must follow Conventional Commits, for example `fix: keep the body byte for byte`.'
    end
    if base == 'main' && !(own && head.match?(TO_MAIN))
      errors << 'Only `release/*` and `hotfix/*` branches go into `main`. Open the pull request into `develop`.'
    end
    errors.concat(body_errors(body)) unless moves_branches?(base: base, head: head, own: own)

    Result.new(errors, screen_warnings(files))
  end

  # A release, or `main` coming back: what they carry was already checked on its own.
  def self.moves_branches?(base:, head:, own:)
    own && ((base == 'main' && head.start_with?('release/')) || (base == 'develop' && head == 'main'))
  end

  def self.body_errors(body)
    errors = []
    errors << 'Link the issue with `Closes #N` at the start of a line.' unless body.match?(ISSUE_LINK)

    boxes = body.scan(/^\s*[-*] \[([ xX])\]/).flatten
    if boxes.empty? || boxes.include?(' ')
      errors << 'Keep the checklist of the template and tick every item, saying why when one does not apply.'
    end
    errors
  end

  def self.screen_warnings(files)
    return [] if files.none? { |file| file.match?(SCREEN_FILE) }
    return [] if files.any? { |file| file.start_with?('design/') }

    ['A screen or its text changed. If the interface changed, update `design/` too.']
  end
end
