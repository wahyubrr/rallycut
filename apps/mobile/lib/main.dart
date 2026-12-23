import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

const ink = Color(0xff0c2626);
const lime = Color(0xffccf75a);
const bridge = MethodChannel('rallycut/video');

void main() => runApp(const RallyCut());

class RallyCut extends StatelessWidget {
  const RallyCut({super.key});
  ThemeData theme(Brightness brightness) {
    final dark = brightness == Brightness.dark;
    return ThemeData(
      colorScheme: ColorScheme.fromSeed(
        seedColor: ink,
        brightness: brightness,
        primary: dark ? lime : ink,
        onPrimary: dark ? ink : Colors.white,
      ),
      scaffoldBackgroundColor: dark
          ? const Color(0xff081b1b)
          : const Color(0xfff2f5f1),
    );
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'RallyCut',
    debugShowCheckedModeBanner: false,
    theme: theme(Brightness.light),
    darkTheme: theme(Brightness.dark),
    home: const Editor(),
  );
}

enum Detection {
  standard(
    'Standard',
    'Keep short points and practice shots using sound and movement.',
  ),
  fast('Fast', 'Scan hit sounds only. Best for recordings with clear audio.'),
  highlight('Highlight', 'Keep exchanges that meet your minimum hit count.');

  const Detection(this.label, this.description);
  final String label, description;
}

class Editor extends StatefulWidget {
  const Editor({super.key});
  @override
  State<Editor> createState() => _EditorState();
}

class _EditorState extends State<Editor> {
  final _scroll = ScrollController();
  Detection mode = Detection.highlight;
  String? file, stage, error, summary;
  double? progress;
  int hits = 3;
  double gap = 4, before = 2.5, after = 2.5, threshold = 9;
  bool allowMissed = true, verifyMotion = true, verifyStrokes = true;
  bool precise = false;
  String court = '';

  bool get usesMotion =>
      mode == Detection.standard ||
      (mode == Detection.highlight && verifyMotion);

  Map<String, double>? get courtArea {
    if (!usesMotion || court.trim().isEmpty) return {};
    final values = court
        .split(',')
        .map((v) => double.tryParse(v.trim()) ?? double.nan)
        .toList();
    if (values.length != 4 || !values.every((v) => v.isFinite && v >= 0)) {
      return null;
    }
    final [left, top, width, height] = values;
    if (left + width > 100 ||
        top + height > 100 ||
        (left * 3.2).round() >= ((left + width) * 3.2).round() ||
        (top * 1.8).round() >= ((top + height) * 1.8).round()) {
      return null;
    }
    return {'left': left, 'top': top, 'width': width, 'height': height};
  }

  bool converting = false;
  bool split = true;
  List<String> outputs = [];
  int selected = 0;
  final saved = <int>{};

  bool settingsChanged = false;

  void changeSetting(VoidCallback change) {
    settingsChanged = true;
    setState(change);
    bridge.invokeMethod<void>('saveSettings', {
      'mode': mode.name,
      'hits': hits,
      'gap': gap,
      'before': before,
      'after': after,
      'threshold': threshold,
      'allowMissed': allowMissed,
      'verifyMotion': verifyMotion,
      'verifyStrokes': verifyStrokes,
      'precise': precise,
      'split': split,
      'court': court,
    });
  }

  Future<void> restoreSettings() async {
    final values = await bridge.invokeMapMethod<String, dynamic>(
      'loadSettings',
    );
    if (!mounted || settingsChanged || values == null) return;
    setState(() {
      mode = Detection.values.firstWhere(
        (m) => m.name == values['mode'],
        orElse: () => mode,
      );
      hits = (values['hits'] as num? ?? hits).clamp(3, 30).toInt();
      gap = (values['gap'] as num? ?? gap).clamp(2, 8).toDouble();
      before = (values['before'] as num? ?? before).clamp(0, 10).toDouble();
      after = (values['after'] as num? ?? after).clamp(0, 10).toDouble();
      threshold = (values['threshold'] as num? ?? threshold)
          .clamp(3, 25)
          .toDouble();
      allowMissed = values['allowMissed'] as bool? ?? allowMissed;
      verifyMotion = values['verifyMotion'] as bool? ?? verifyMotion;
      verifyStrokes = values['verifyStrokes'] as bool? ?? verifyStrokes;
      precise = values['precise'] as bool? ?? precise;
      split = values['split'] as bool? ?? split;
      court = values['court'] as String? ?? court;
    });
  }

  @override
  void initState() {
    super.initState();
    restoreSettings();
    bridge.setMethodCallHandler((call) async {
      if (call.method == 'progress' && mounted && converting) {
        setState(() {
          stage = call.arguments['stage'] as String;
          progress = (call.arguments['fraction'] as num).toDouble();
        });
      }
    });
  }

  @override
  void dispose() {
    _scroll.dispose();
    bridge.setMethodCallHandler(null);
    super.dispose();
  }

  void updateSummary(Map result) {
    final seconds = (result['seconds'] as num).round();
    final count = result['count'];
    summary =
        '$count ${count == 1 ? 'clip' : 'clips'}  •  ${seconds ~/ 60}:${(seconds % 60).toString().padLeft(2, '0')}  •  ${outputs.length == 1 ? '1 MOV' : '${outputs.length} MOVs'}';
  }

  Future<void> invoke(String action, {bool all = false}) async {
    final indices = all
        ? [
            for (var i = 0; i < outputs.length; i++)
              if (action != 'save' || !saved.contains(i)) i,
          ]
        : [selected];
    if (stage != null && action != 'cancel') return;
    String? completedExport;
    if (action != 'cancel') {
      setState(() {
        error = null;
        converting = action == 'convert';
        progress = null;
        stage = switch (action) {
          'convert' => 'Opening recording',
          'save' => 'Saving to Photos…',
          'files' || 'photos' => 'Loading recording…',
          _ => 'Please wait…',
        };
      });
    }
    try {
      final result = await bridge.invokeMethod<Object?>(
        action,
        action == 'convert'
            ? {
                'mode': mode.index,
                'hits': hits,
                'gap': gap,
                'before': before,
                'after': after,
                'bridge': allowMissed,
                'motion': usesMotion,
                'strokes': usesMotion && verifyStrokes,
                'threshold': threshold,
                'precise': precise,
                'split': split,
                ...?courtArea,
              }
            : action == 'preview'
            ? {'index': selected, 'saved': saved.toList()}
            : const {'save', 'share'}.contains(action)
            ? indices
            : null,
      );
      if (!mounted) return;
      if (action == 'preview' && result is Map) {
        final index = result['index'] as int;
        if (index >= 0 && index < outputs.length) selected = index;
        saved
          ..clear()
          ..addAll((result['saved'] as List).cast<int>());
        if (result['seconds'] != null) updateSummary(result);
      }
      if (action == 'save') saved.addAll(indices);
      if (result is String) {
        file = result;
        summary = null;
        outputs = [];
        saved.clear();
      }
      if (action == 'convert' && result is Map) {
        outputs = (result['files'] as List).cast<String>();
        selected = 0;
        saved.clear();
        updateSummary(result);
        completedExport = summary;
      }
    } on PlatformException catch (e) {
      error = e.message ?? 'Could not process this recording.';
    } finally {
      if (mounted && action != 'cancel') {
        setState(() {
          stage = null;
          converting = false;
        });
      }
    }
    if (mounted && completedExport != null) {
      await showExportComplete(completedExport);
      if (!mounted || !_scroll.hasClients) return;
      await _scroll.animateTo(
        _scroll.position.maxScrollExtent,
        duration: const Duration(milliseconds: 350),
        curve: Curves.easeOutCubic,
      );
    }
  }

  Future<void> showExportComplete(String details) => showDialog<void>(
    context: context,
    barrierDismissible: false,
    builder: (dialogContext) => PopScope(
      canPop: false,
      child: AlertDialog(
        scrollable: true,
        icon: Icon(
          Icons.check_circle,
          size: 48,
          color: Theme.of(dialogContext).colorScheme.primary,
        ),
        title: const Text('Export complete'),
        content: Text(
          '$details\n\nSave to Photos or share to Files to keep a permanent copy.',
          textAlign: TextAlign.center,
        ),
        actions: [
          FilledButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Done'),
          ),
        ],
      ),
    ),
  );

  Widget setting(
    String title,
    double value,
    double min,
    double max,
    ValueChanged<double> update, {
    bool seconds = true,
  }) => Column(
    children: [
      Row(
        children: [
          Expanded(child: Text(title)),
          Text(
            seconds
                ? '${value.toStringAsFixed(1)} s'
                : value.toStringAsFixed(0),
          ),
        ],
      ),
      Slider(
        min: min,
        max: max,
        value: value,
        divisions: ((max - min) * (seconds ? 2 : 1)).round(),
        onChanged: (v) => changeSetting(() => update(v)),
      ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final busy = stage != null;
    final heading = theme.textTheme.titleMedium?.copyWith(
      fontWeight: FontWeight.w700,
    );
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 570),
            child: SingleChildScrollView(
              controller: _scroll,
              padding: const EdgeInsets.fromLTRB(20, 20, 20, 36),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      const CircleAvatar(
                        backgroundColor: ink,
                        child: Icon(Icons.sports_tennis, color: lime),
                      ),
                      const SizedBox(width: 12),
                      Text(
                        'RallyCut',
                        style: theme.textTheme.headlineMedium?.copyWith(
                          fontWeight: FontWeight.w800,
                          letterSpacing: -1,
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 24),
                  Container(
                    padding: const EdgeInsets.all(20),
                    decoration: BoxDecoration(
                      color: ink,
                      borderRadius: BorderRadius.circular(24),
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        const Icon(Icons.movie_outlined, color: lime, size: 32),
                        const SizedBox(height: 16),
                        Text(
                          file ?? 'Choose a recording',
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.titleLarge?.copyWith(
                            color: Colors.white,
                            fontWeight: FontWeight.bold,
                          ),
                        ),
                        const SizedBox(height: 6),
                        const Text(
                          'Video with sound • Processed on this device',
                          style: TextStyle(color: Colors.white70),
                        ),
                        const SizedBox(height: 18),
                        Row(
                          children: [
                            for (final name in ['Photos', 'Files'])
                              Expanded(
                                child: Padding(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 3,
                                  ),
                                  child: FilledButton(
                                    style: FilledButton.styleFrom(
                                      backgroundColor: lime,
                                      foregroundColor: ink,
                                    ),
                                    onPressed: busy
                                        ? null
                                        : () => invoke(name.toLowerCase()),
                                    child: Text(name),
                                  ),
                                ),
                              ),
                          ],
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(height: 22),
                  Text('Detection', style: heading),
                  const SizedBox(height: 10),
                  SegmentedButton<Detection>(
                    showSelectedIcon: false,
                    style: SegmentedButton.styleFrom(
                      padding: const EdgeInsets.symmetric(horizontal: 4),
                    ),
                    segments: [
                      for (final option in const [
                        Detection.highlight,
                        Detection.standard,
                        Detection.fast,
                      ])
                        ButtonSegment(value: option, label: Text(option.label)),
                    ],
                    selected: {mode},
                    onSelectionChanged: busy
                        ? null
                        : (values) => changeSetting(() => mode = values.single),
                  ),
                  const SizedBox(height: 12),
                  Text(mode.description),
                  if (mode == Detection.highlight)
                    AbsorbPointer(
                      absorbing: busy,
                      child: Column(
                        children: [
                          const SizedBox(height: 12),
                          Row(
                            children: [
                              const Expanded(
                                child: Text('Minimum hits per rally'),
                              ),
                              IconButton(
                                tooltip: 'Fewer hits',
                                onPressed: hits <= 3
                                    ? null
                                    : () => changeSetting(() => hits--),
                                icon: const Icon(Icons.remove),
                              ),
                              Text('$hits'),
                              IconButton(
                                tooltip: 'More hits',
                                onPressed: hits >= 30
                                    ? null
                                    : () => changeSetting(() => hits++),
                                icon: const Icon(Icons.add),
                              ),
                            ],
                          ),
                          setting('Maximum hit gap', gap, 2, 8, (v) => gap = v),
                          setting(
                            'Before first hit',
                            before,
                            0,
                            10,
                            (v) => before = v,
                          ),
                          setting(
                            'After last hit',
                            after,
                            0,
                            10,
                            (v) => after = v,
                          ),
                          SwitchListTile(
                            contentPadding: EdgeInsets.zero,
                            title: const Text('Allow missed hits'),
                            subtitle: const Text(
                              'Keep a longer gap when nearby hits match the rhythm. Only detected hits count.',
                            ),
                            value: allowMissed,
                            onChanged: (v) =>
                                changeSetting(() => allowMissed = v),
                          ),
                          SwitchListTile(
                            contentPadding: EdgeInsets.zero,
                            title: const Text('Verify player movement'),
                            subtitle: Text(
                              verifyMotion
                                  ? 'Check video and sound together.'
                                  : 'Use sound only for faster detection.',
                            ),
                            value: verifyMotion,
                            onChanged: (v) =>
                                changeSetting(() => verifyMotion = v),
                          ),
                          if (verifyMotion)
                            SwitchListTile(
                              contentPadding: EdgeInsets.zero,
                              title: const Text(
                                'Require two stroke-like movements',
                              ),
                              subtitle: const Text(
                                'Check for swings and filter repeated ball bounces.',
                              ),
                              value: verifyStrokes,
                              onChanged: (v) =>
                                  changeSetting(() => verifyStrokes = v),
                            ),
                        ],
                      ),
                    ),
                  AbsorbPointer(
                    absorbing: busy,
                    child: ExpansionTile(
                      key: const PageStorageKey('quality'),
                      tilePadding: EdgeInsets.zero,
                      title: const Text('Detection and quality'),
                      subtitle: Text(
                        courtArea == null
                            ? 'Check the court area'
                            : 'Threshold ${threshold.round()} • ${precise ? "Precise cuts" : "Original quality"}',
                      ),
                      children: [
                        setting(
                          'Detection threshold',
                          threshold,
                          3,
                          25,
                          (v) => threshold = v,
                          seconds: false,
                        ),
                        const Text(
                          'Raise the threshold to reduce false hits. Default 9.',
                        ),
                        if (usesMotion) ...[
                          const SizedBox(height: 16),
                          TextFormField(
                            key: const PageStorageKey('court-area'),
                            initialValue: court,
                            autocorrect: false,
                            onChanged: (v) => changeSetting(() => court = v),
                            decoration: InputDecoration(
                              labelText: 'Court area (%)',
                              hintText: 'Left, top, width, height',
                              helperText: 'Leave blank for automatic defaults or enter four percentages, e.g. 10, 50, 80, 50.',
                              helperMaxLines: 3,
                              errorText: courtArea == null
                                  ? 'Enter four values that fit inside the video.'
                                  : null,
                              errorMaxLines: 2,
                              border: const OutlineInputBorder(),
                            ),
                          ),
                        ],
                        SwitchListTile(
                          contentPadding: EdgeInsets.zero,
                          title: const Text('Precise cuts'),
                          subtitle: const Text(
                            'Re-encode video and audio. This can take longer and affect quality.',
                          ),
                          value: precise,
                          onChanged: (v) => changeSetting(() => precise = v),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(height: 18),
                  Text('Export', style: heading),
                  const SizedBox(height: 10),
                  SegmentedButton<bool>(
                    showSelectedIcon: false,
                    segments: const [
                      ButtonSegment(value: true, label: Text('Separate clips')),
                      ButtonSegment(value: false, label: Text('Combined')),
                    ],
                    selected: {split},
                    onSelectionChanged: busy
                        ? null
                        : (values) =>
                              changeSetting(() => split = values.single),
                  ),
                  const SizedBox(height: 16),
                  if (error != null)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 12),
                      child: Text(
                        error!,
                        style: TextStyle(color: theme.colorScheme.error),
                      ),
                    ),
                  if (busy) ...[
                    LinearProgressIndicator(value: progress),
                    const SizedBox(height: 10),
                    Text(
                      progress == null
                          ? stage!
                          : '$stage  •  ${(progress! * 100).round()}%',
                    ),
                    if (converting) ...[
                      const Text(
                        'Keep RallyCut open. Long recordings can take several minutes.',
                      ),
                      TextButton(
                        onPressed: () => invoke('cancel'),
                        child: const Text('Cancel'),
                      ),
                    ],
                  ] else ...[
                    FilledButton.icon(
                      onPressed: file == null || courtArea == null
                          ? null
                          : () => invoke('convert'),
                      icon: const Icon(Icons.content_cut),
                      style: FilledButton.styleFrom(
                        minimumSize: const Size.fromHeight(54),
                      ),
                      label: const Text('Create highlights'),
                    ),
                    const SizedBox(height: 10),
                    Text(
                      '${split ? "One MOV per clip" : "One combined MOV"} • ${precise ? "Re-encoded" : "Original video quality"}',
                      textAlign: TextAlign.center,
                    ),
                    if (summary != null) ...[
                      const Divider(height: 32),
                      Text('Latest export', style: heading),
                      Text(summary!),
                      if (outputs.length > 1) ...[
                        const SizedBox(height: 12),
                        Wrap(
                          spacing: 10,
                          runSpacing: 6,
                          children: [
                            OutlinedButton(
                              onPressed: () => invoke('share', all: true),
                              child: const Text('Share all'),
                            ),
                            FilledButton(
                              onPressed: saved.length == outputs.length
                                  ? null
                                  : () => invoke('save', all: true),
                              child: Text(
                                saved.length == outputs.length
                                    ? 'All saved to Photos'
                                    : saved.isEmpty
                                    ? 'Save all to Photos'
                                    : 'Save remaining to Photos',
                              ),
                            ),
                          ],
                        ),
                        const Divider(height: 24),
                        const Text(
                          'In Preview, swipe left or right to change clips and down to close.',
                          textAlign: TextAlign.center,
                        ),
                        Row(
                          children: [
                            IconButton(
                              tooltip: 'Previous clip',
                              onPressed: selected == 0
                                  ? null
                                  : () => setState(() => selected--),
                              icon: const Icon(Icons.chevron_left),
                            ),
                            Expanded(
                              child: Column(
                                children: [
                                  Text(
                                    'Clip ${selected + 1} of ${outputs.length}',
                                  ),
                                  Text(
                                    outputs[selected],
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: theme.textTheme.bodySmall,
                                  ),
                                ],
                              ),
                            ),
                            IconButton(
                              tooltip: 'Next clip',
                              onPressed: selected + 1 == outputs.length
                                  ? null
                                  : () => setState(() => selected++),
                              icon: const Icon(Icons.chevron_right),
                            ),
                          ],
                        ),
                      ],
                      const SizedBox(height: 10),
                      Wrap(
                        spacing: 10,
                        children: [
                          OutlinedButton(
                            onPressed: () => invoke('preview'),
                            child: const Text('Preview'),
                          ),
                          OutlinedButton(
                            onPressed: () => invoke('share'),
                            child: const Text('Share'),
                          ),
                          FilledButton(
                            onPressed: saved.contains(selected)
                                ? null
                                : () => invoke('save'),
                            child: Text(
                              saved.contains(selected)
                                  ? 'Saved to Photos'
                                  : 'Save to Photos',
                            ),
                          ),
                        ],
                      ),
                      if (saved.length < outputs.length)
                        const Text(
                          'Save your clips before exporting again, choosing another recording or closing the app.',
                        ),
                    ],
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
