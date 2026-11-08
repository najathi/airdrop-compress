# Graph Report - airdrop-compress  (2026-11-08)

## Corpus Check
- Corpus is ~41,317 words - fits in a single context window. You may not need a graph.

## Summary
- 917 nodes · 1960 edges · 50 communities (32 shown, 18 thin omitted)
- Extraction: 91% EXTRACTED · 9% INFERRED · 0% AMBIGUOUS · INFERRED: 171 edges (avg confidence: 0.89)
- Token cost: 0 input · 0 output recorded by Graphify; delegated semantic extraction usage was unavailable, so actual token use is higher.
- Graph health: 244 dangling-endpoint edges in the raw extraction; 128 repeated undirected endpoint pairs collapse in the exported graph. The graph remains usable, but some relationships may be incomplete.

## Community Hubs (Navigation)
- Plugin Processing Pipeline
- macOS System Integration
- CLI Entry Point
- Watcher Lifecycle Controls
- Plugin Discovery and Validation
- Project Documentation and Security
- Dashboard JavaScript
- Conversion Engine
- Release Workflow
- Activity and Queue Events
- Continuous Integration Workflow
- Example SVG Plugin
- DMG Background Artwork
- Activity Log Storage
- App Icon Variants
- Bug Report Template
- Engine Behavior Tests
- Feature Request Template
- Plugin Screen
- UI API Bridge
- Screenshot Capture Tool
- Menu Bar Integration
- Menu Controller Actions
- About Screen Dark
- About Screen Light
- Processed File Store
- Application Lifecycle
- Image Settings Dark
- Desktop Web UI
- Site Link Checker
- Dashboard Dark
- Dashboard Light
- Dependency Update Workflow
- Watcher Thread Lifecycle
- Image Settings Features
- Batched Notifications
- Issue Template Configuration
- Application Icon Design
- Interface Navigation
- File Completion Detection
- Packaging Build Script
- Update Check Test
- Pull Request Checklist
- Runtime Package Requirements
- Development Package Requirements
- 404 Navigation

## God Nodes (most connected - your core abstractions)
1. `Engine` - 48 edges
2. `Api` - 40 edges
3. `Settings` - 35 edges
4. `SettingsManager` - 34 edges
5. `PluginManager` - 33 edges
6. `Job` - 26 edges
7. `SkipFile` - 25 edges
8. `ActivityLog` - 21 edges
9. `App` - 20 edges
10. `bindActions()` - 19 edges

## Surprising Connections (you probably didn't know these)
- `Local file processing` --semantically_similar_to--> `Local processing and original preservation message`  [INFERRED] [semantically similar]
  README.md → site/index.html
- `Detection, routing, filtering, processing and placement` --semantically_similar_to--> `Automatic web-ready AirDrop conversion`  [INFERRED] [semantically similar]
  docs/ARCHITECTURE.md → site/index.html
- `Gatekeeper first launch confirmation` --semantically_similar_to--> `Illustrated Gatekeeper and folder permission steps`  [INFERRED] [semantically similar]
  docs/INSTALL.md → packaging/How to open AirDrop Compress.html
- `env()` --uses--> `ActivityLog`  [INFERRED]
  tests/test_engine.py → airdrop_compress/activity.py
- `env()` --uses--> `Engine`  [INFERRED]
  tests/test_engine.py → airdrop_compress/engine.py

## Import Cycles
- None detected.

## Hyperedges (group relationships)
- **Untrusted file defenses** — security_untrusted_airdrop_files, docs_plugins_allowlist_sandbox, docs_formats_archive_safety_limits, docs_user_guide_airdrop_origin_filter [INFERRED 0.85]
- **Conversion user journey** — docs_architecture_file_processing_flow, airdrop_compress_ui_web_index_dashboard, site_index_web_ready_automatic_conversion [INFERRED 0.85]

## Communities (50 total, 18 thin omitted)

### Community 0 - "Plugin Processing Pipeline"
Cohesion: 0.06
Nodes (51): parse_version(), PluginProcessor, Job, Output, Processor, Result, SkipFile, check_archive() (+43 more)

### Community 1 - "macOS System Integration"
Cohesion: 0.05
Nodes (25): copy_quarantine(), _domain(), launcher_command(), move_to_trash(), notify(), open_path(), open_privacy_settings(), open_url() (+17 more)

### Community 2 - "CLI Entry Point"
Cohesion: 0.05
Nodes (24): main(), run_watcher(), setup_logging(), validate_plugin(), app_bundle(), ensure_dirs(), is_frozen(), resource() (+16 more)

### Community 3 - "Watcher Lifecycle Controls"
Cohesion: 0.07
Nodes (23): legacy_service_installed(), _apply_section(), _coerce(), describe(), DocumentSettings, from_dict(), GeneralSettings, migrate() (+15 more)

### Community 4 - "Plugin Discovery and Validation"
Cohesion: 0.11
Nodes (24): load_manifest(), plugin_digest(), PluginInfo, PluginManager, sandbox_available(), sandbox_profile(), setting_spec_problem(), validate_setting() (+16 more)

### Community 5 - "Project Documentation and Security"
Cohesion: 0.06
Nodes (38): Changelog, Version 2.1 security hardening, Contributing Guide, Architecture, Detection, routing, filtering, processing and placement, Website Deployment, GitHub Pages documentation build and deployment, Frequently Asked Questions (+30 more)

### Community 6 - "Dashboard JavaScript"
Cohesion: 0.17
Nodes (35): ago(), api(), approvePlugin(), bindActions(), bindSettings(), busy(), checkUpdates(), compare() (+27 more)

### Community 7 - "Conversion Engine"
Cohesion: 0.10
Nodes (3): Engine, _EventHandler, is_relevant()

### Community 8 - "Release Workflow"
Cohesion: 0.06
Nodes (33): runs-on, steps, concurrency, cancel-in-progress, group, environment, needs, runs-on (+25 more)

### Community 9 - "Activity and Queue Events"
Cohesion: 0.10
Nodes (6): fit_name(), friendly_error(), QueueItem, seo_slug(), sha256(), test_seo_slug()

### Community 10 - "Continuous Integration Workflow"
Cohesion: 0.08
Nodes (23): concurrency, cancel-in-progress, group, jobs, test, name, on, pull_request (+15 more)

### Community 11 - "Example SVG Plugin"
Cohesion: 0.20
Nodes (10): minify(), process(), build_docs(), docs_nav(), fill(), first_paragraph(), json_ld(), main() (+2 more)

### Community 12 - "DMG Background Artwork"
Cohesion: 0.15
Nodes (10): draw(), font(), main(), alpha_png(), animated_gif(), _gradient(), photo_heic(), photo_jpeg() (+2 more)

### Community 13 - "Activity Log Storage"
Cohesion: 0.14
Nodes (4): Activity, ActivityLog, login_item_installed(), FakeApp

### Community 14 - "App Icon Variants"
Cohesion: 0.11
Nodes (18): Concentric AirDrop style arcs, Blue to indigo rounded square background, Down arrow entering a tray, AirDrop Compress Apple touch icon, Concentric AirDrop style arcs, Blue to indigo rounded square background, Down arrow entering a tray, AirDrop Compress 32 pixel favicon (+10 more)

### Community 15 - "Bug Report Template"
Cohesion: 0.12
Nodes (15): description, label, options, placeholder, render, value, body, attributes (+7 more)

### Community 16 - "Engine Behavior Tests"
Cohesion: 0.35
Nodes (14): start(), test_convert_now_ignores_dedupe(), test_damaged_image_gets_a_clear_message(), test_duplicates_and_name_collisions(), test_empty_files_are_skipped_quickly(), test_long_names_and_quarantine_are_kept(), test_new_files_are_converted_and_originals_untouched(), test_only_one_engine_at_a_time() (+6 more)

### Community 17 - "Feature Request Template"
Cohesion: 0.14
Nodes (13): description, label, options, body, attributes, id, type, validations (+5 more)

### Community 18 - "Plugin Screen"
Cohesion: 0.19
Nodes (12): Plugin activation and reapproval after file changes, Plugin installation from file or folder, SVG Minifier options: comments and decimal places, Internet and program access require approval, AirDrop Compress Plugins screen, dark theme, Active SVG Minifier plugin, Plugin activation and reapproval after file changes, Plugin installation from file or folder (+4 more)

### Community 19 - "UI API Bridge"
Cohesion: 0.22
Nodes (4): fetch_update_info(), parse_version(), _ssl_context(), test_update_check_rejects_unexpected_data()

### Community 20 - "Screenshot Capture Tool"
Cohesion: 0.26
Nodes (6): capture(), js(), run(), shot(), main(), make_demo_files()

### Community 23 - "About Screen Dark"
Cohesion: 0.17
Nodes (12): About view dark theme, Application log, Automation solutions, Custom app development, Email business inquiries, Enterprise and bulk deployment, Features and integrations, Local settings history and plugins (+4 more)

### Community 24 - "About Screen Light"
Cohesion: 0.17
Nodes (12): About view light theme, Application log, Automation solutions, Custom app development, Email business inquiries, Enterprise and bulk deployment, Features and integrations, Local settings history and plugins (+4 more)

### Community 27 - "Image Settings Dark"
Cohesion: 0.24
Nodes (11): Compression effort setting, Image conversion toggle, Images settings dark theme, Location metadata removal, Lossless PNG graphics, Output format choices, Responsive image size, Supported source image formats (+3 more)

### Community 29 - "Desktop Web UI"
Cohesion: 0.22
Nodes (4): on_drop(), free_port(), json_dumps(), run_app()

### Community 31 - "Dashboard Dark"
Cohesion: 0.27
Nodes (10): AirDrop folder watcher, Automatic file processing, Conversion activity history, Dashboard dark theme, Document Markdown conversion, Image WebP conversion, Manual file drop conversion, Original file preservation (+2 more)

### Community 32 - "Dashboard Light"
Cohesion: 0.27
Nodes (10): AirDrop folder watcher, Automatic file processing, Conversion activity history, Dashboard light theme, Document Markdown conversion, Image WebP conversion, Manual file drop conversion, Original file preservation (+2 more)

### Community 33 - "Dependency Update Workflow"
Cohesion: 0.25
Nodes (7): interval, updates, directory, open-pull-requests-limit, package-ecosystem, schedule, version

### Community 35 - "Image Settings Features"
Cohesion: 0.33
Nodes (7): Location metadata removal, Lossless WebP for PNG graphics, Image output formats: Auto, WebP, AVIF, JPEG, WebP quality 80 and balanced compression effort, AirDrop Compress Images settings screen, Optional target file size, WebP recommended browser format

### Community 37 - "Issue Template Configuration"
Cohesion: 0.33
Nodes (5): blank_issues_enabled, contact_links, about, name, url

### Community 38 - "Application Icon Design"
Cohesion: 0.40
Nodes (5): AirDrop Compress app icon, AirDrop style signal rings, Blue to violet gradient, Downward compression arrow, Output tray

### Community 39 - "Interface Navigation"
Cohesion: 0.50
Nodes (4): Dashboard activity and savings, Application Interface, Plugin installation and approval controls, Image, document and general settings controls

## Knowledge Gaps
- **81 isolated node(s):** `Pull Request Template`, `First Launch Guide`, `Development Dependencies`, `Runtime Dependencies`, `404 Page` (+76 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 326 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **18 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Engine` connect `Conversion Engine` to `Plugin Processing Pipeline`, `macOS System Integration`, `Watcher Thread Lifecycle`, `Watcher Lifecycle Controls`, `CLI Entry Point`, `Activity and Queue Events`, `Activity Log Storage`, `Engine Behavior Tests`, `Processed File Store`, `Application Lifecycle`, `Desktop Web UI`?**
  _High betweenness centrality (0.057) - this node is a cross-community bridge._
- **Are the 14 inferred relationships involving `Engine` (e.g. with `Activity` and `ActivityLog`) actually correct?**
  _`Engine` has 14 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Pull Request Template`, `First Launch Guide`, `Development Dependencies` to the rest of the system?**
  _81 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `Plugin Processing Pipeline` be split into smaller, more focused modules?**
  _Cohesion score 0.0568986568986569 - nodes in this community are weakly interconnected._
- **Why does `Api` connect `macOS System Integration` to `Watcher Lifecycle Controls`, `Application Lifecycle`, `UI API Bridge`, `Desktop Web UI`?**
  _High betweenness centrality (0.041) - this node is a cross-community bridge._
- **Are the 3 inferred relationships involving `Api` (e.g. with `ValidationError` and `App`) actually correct?**
  _`Api` has 3 INFERRED edges - model-reasoned connections that need verification._
- **Should `macOS System Integration` be split into smaller, more focused modules?**
  _Cohesion score 0.05225225225225225 - nodes in this community are weakly interconnected._
