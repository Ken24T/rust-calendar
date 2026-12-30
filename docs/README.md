# Rust Calendar — Documentation Index

This folder contains design documents, architecture guides, and planning
materials for the Rust Calendar project.

## Current Documentation

- [USER_GUIDE.md](USER_GUIDE.md) — How to use Rust Calendar (end user guide)
- [FEATURES.md](FEATURES.md) — Concise feature summary
- [Outlook pilot](OUTLOOK_SETUP.md) — Connect a Microsoft 365 work calendar and manage standalone appointments
- [ARCHITECTURE.md](ARCHITECTURE.md) — Application architecture, module layout, and data flow
- [MODULARITY.md](MODULARITY.md) — Code organisation guidelines and file size limits
- [System tray and window placement](USER_GUIDE.md#system-tray) · [Original proposal](SYSTEM_TRAY_IMPLEMENTATION.md)
- [TESTING.md](TESTING.md) — Testing philosophy, patterns, and coverage requirements
- [UI_SYSTEM.md](UI_SYSTEM.md) — UI system overview: views, customisation, shortcuts
- [FUTURE_ENHANCEMENTS.md](FUTURE_ENHANCEMENTS.md) — Planned future improvements

## Feature Planning — Google Calendar Sync

- [GOOGLE_CALENDAR_STAGE1_ROADMAP.md](GOOGLE_CALENDAR_STAGE1_ROADMAP.md) — Stage 1 roadmap for read-only ICS feed sync
- [GOOGLE_CALENDAR_STAGE1_SLICES.md](GOOGLE_CALENDAR_STAGE1_SLICES.md) — Implementation slices (S1–S6+) for Stage 1
- [GOOGLE_OAUTH_SETUP.md](GOOGLE_OAUTH_SETUP.md) — End-user setup guide for Google OAuth and writable CRUD sync
- [GOOGLE_CALENDAR_STAGE2_OPERATIONS.md](GOOGLE_CALENDAR_STAGE2_OPERATIONS.md) — Stage 2 writable sync operations, recovery, and audit guidance
