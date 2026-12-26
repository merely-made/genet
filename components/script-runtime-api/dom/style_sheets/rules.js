
  var RULE_LIST = kinds('rule-list'), RULE = kinds('style', 'nested-declarations', 'import', 'font-face',
    'media', 'supports', 'container', 'layer-block', 'layer-statement', 'keyframes', 'keyframe', 'counter-style',
    'namespace');
  var GROUP = kinds('style', 'media', 'supports', 'container', 'layer-block');
  var CONDITION = kinds('media', 'supports', 'container');
  var STYLE = kinds('style'), NESTED = kinds('nested-declarations'), IMPORT = kinds('import');
  var FONT_FACE = kinds('font-face'), MEDIA = kinds('media'), SUPPORTS = kinds('supports');
  var CONTAINER = kinds('container'), LAYER = kinds('layer-block'), LAYERS = kinds('layer-statement');
  var KEYFRAMES = kinds('keyframes'), KEYFRAME = kinds('keyframe'), COUNTER_STYLE = kinds('counter-style');
  var NAMESPACE = kinds('namespace');
  var TYPES = { __proto__: null, 'style': 1, 'import': 3, 'media': 4, 'font-face': 5, 'keyframes': 7,
    'keyframe': 8, 'namespace': 10, 'counter-style': 11, 'supports': 12 };
  var REFUSALS = { __proto__: null,
    IndexSizeError: 'The list has no such place',
    HierarchyRequestError: 'A rule of this kind cannot stand there',
    InvalidStateError: 'Namespaces only change while the sheet has no other rules',
    SyntaxError: 'The text is not one valid rule' };

  function step(path, index) { return path === '' ? '' + index : path + '/' + index; }
  function groupPath(list) { return list.rule === null ? list.prefix : rulePath(list.rule); }
  function rulePath(rule) { return step(groupPath(rule.list), rule.index); }
  function topOf(list) {
    while (list.rule !== null) list = list.rule.list;
    return list;
  }
  function sheetAround(rule) {
    var sheet = topOf(rule.list).sheet;
    return sheet && sheet.object;
  }
  function factOf(rule, name, argument) {
    var top = topOf(rule.list);
    return ruleFact(dom.nodeRef(top.home), top.key, rulePath(rule), name, argument || '');
  }
  function editRule(rule, part, text) {
    var top = topOf(rule.list);
    return ruleEdit(dom.nodeRef(top.home), top.key, rulePath(rule), part, text) !== null;
  }
  function accepted(answer) {
    if (answer !== null && REFUSALS[answer]) throw new DOMException(REFUSALS[answer], answer);
    return answer;
  }

  function makeList(shapes, home, key, prefix, sheet, rule) {
    return { kind: 'rule-list', shapes: shapes, home: home, key: key, prefix: prefix, sheet: sheet,
      rule: rule, known: [], object: null };
  }
  function shown(list) {
    var object = indexed(create(CSSRuleList.prototype), function() { return lengthOf(list); },
      function(index) { return ruleAt(list, index).object; });
    return remember(object, list);
  }
  function rulesOf(rule) {
    return rule.rules || (rule.rules = shown(makeList(rule.list.shapes, null, null, '', null, rule)));
  }
  function lengthOf(list) {
    var top = topOf(list);
    return +ruleFact(dom.nodeRef(top.home), top.key, groupPath(list), 'count', '');
  }
  function ruleAt(list, index) {
    var rule = list.known[index];
    if (rule) return rule;
    var top = topOf(list);
    var kind = ruleFact(dom.nodeRef(top.home), top.key, step(groupPath(list), index), 'kind', '');
    if (kind === null) return null;
    rule = { kind: kind, list: list, index: index, rules: null, media: null, style: null, sheet: null,
      names: null, object: null };
    var object = create(list.shapes[kind]);
    if (kind === 'keyframes') {
      object = indexed(object, function() { return lengthOf(rulesOf(rule)); },
        function(index) { return ruleAt(rulesOf(rule), index).object; });
    }
    know(list.known, index, remember(object, rule));
    return rule;
  }
  function know(known, index, rule) {
    if (rule) rule.index = index;
    define(known, index, { configurable: true, enumerable: true, writable: true, value: rule });
  }
  function insertInto(list, text, index) {
    var top = topOf(list), known = list.known;
    accepted(ruleInsert(dom.nodeRef(top.home), top.key, groupPath(list), text, index));
    for (var place = known.length; place > index; place--) know(known, place, known[place - 1]);
    if (index < known.length) know(known, index, undefined);
    return index;
  }
  function deleteFrom(list, index) {
    var top = topOf(list), known = list.known, rule = known[index], prefix = top.prefix;
    if (rule && rule.kind === 'import') importedSheet(rule);
    for (var around = list; around.rule !== null; around = around.rule.list) prefix = step(prefix, 0);
    var key = accepted(
      ruleDelete(dom.nodeRef(top.home), top.key, groupPath(list), index, rule ? 'keep' : ''));
    if (index >= known.length) return;
    for (var place = index + 1; place < known.length; place++) know(known, place - 1, known[place]);
    known.length--;
    if (!rule) return;
    rule.list = makeList(list.shapes, top.home, key, prefix, null, null);
    know(rule.list.known, 0, rule);
    releaseWith(rule.object, top.home, key);
  }
  function importedSheet(rule) {
    var key = factOf(rule, 'sheet');
    if (key !== null && (rule.sheet === null || rule.sheet.key !== key)) {
      rule.sheet = makeSheet(topOf(rule.list).home, key, rule);
    }
    return rule.sheet && rule.sheet.object;
  }
  function styleOf(rule) { return declarationsOf(rule, given.ruleStyle); }
  function descriptorsOf(rule) { return declarationsOf(rule, given.fontFaceStyle); }
  function declarationsOf(rule, make) {
    return rule.style || (rule.style = make(rule.object,
      function() { return factOf(rule, 'declarations') || ''; },
      function(text) { editRule(rule, 'declarations', text); }));
  }
  function ruleMedia(rule) {
    return rule.media || (rule.media = makeMediaList(
      function() { return factOf(rule, 'condition') || ''; },
      function(text) { editRule(rule, 'media', text); }));
  }

  class CSSRuleList {
    constructor() { illegal(); }
    get length() { return lengthOf(stateOf(this, RULE_LIST)); }
    item(index) {
      var list = stateOf(this, RULE_LIST);
      needArguments(arguments, 1, 'item');
      var rule = ruleAt(list, index >>> 0);
      return rule && rule.object;
    }
  }
  exposeList(CSSRuleList);

  class CSSRule {
    constructor() { illegal(); }
    get type() { return TYPES[stateOf(this, RULE).kind] || 0; }
    get cssText() { return factOf(stateOf(this, RULE), 'text'); }
    set cssText(text) { stateOf(this, RULE); `${text}`; }
    get parentRule() {
      var around = stateOf(this, RULE).list.rule;
      return around && around.object;
    }
    get parentStyleSheet() { return sheetAround(stateOf(this, RULE)); }
  }
  expose(CSSRule);
  ['STYLE', 'CHARSET', 'IMPORT', 'MEDIA', 'FONT_FACE', 'PAGE', 'KEYFRAMES', 'KEYFRAME', 'MARGIN', 'NAMESPACE',
   'COUNTER_STYLE', 'SUPPORTS', null, 'FONT_FEATURE_VALUES'].forEach(function(name, index) {
    if (!name) return;
    var constant = { enumerable: true, value: index + 1 };
    define(CSSRule, name + '_RULE', constant);
    define(CSSRule.prototype, name + '_RULE', constant);
  });

  class CSSGroupingRule extends CSSRule {
    get cssRules() { return rulesOf(stateOf(this, GROUP)).object; }
    insertRule(rule, index = 0) {
      var list = rulesOf(stateOf(this, GROUP));
      needArguments(arguments, 1, 'insertRule');
      return insertInto(list, `${rule}`, index >>> 0);
    }
    deleteRule(index) {
      var list = rulesOf(stateOf(this, GROUP));
      needArguments(arguments, 1, 'deleteRule');
      deleteFrom(list, index >>> 0);
    }
  }
  expose(CSSGroupingRule);

  class CSSStyleRule extends CSSGroupingRule {
    get selectorText() { return factOf(stateOf(this, STYLE), 'selector'); }
    set selectorText(text) { editRule(stateOf(this, STYLE), 'selector', `${text}`); }
    get style() { return styleOf(stateOf(this, STYLE)); }
    set style(text) { styleOf(stateOf(this, STYLE)).cssText = text; }
  }
  expose(CSSStyleRule);

  class CSSNestedDeclarations extends CSSRule {
    get style() { return styleOf(stateOf(this, NESTED)); }
    set style(text) { styleOf(stateOf(this, NESTED)).cssText = text; }
  }
  expose(CSSNestedDeclarations);

  class CSSImportRule extends CSSRule {
    get href() { return factOf(stateOf(this, IMPORT), 'href'); }
    get media() { return ruleMedia(stateOf(this, IMPORT)); }
    set media(text) { ruleMedia(stateOf(this, IMPORT)).mediaText = text; }
    get styleSheet() { return importedSheet(stateOf(this, IMPORT)); }
    get layerName() { return factOf(stateOf(this, IMPORT), 'layer'); }
    get supportsText() { return factOf(stateOf(this, IMPORT), 'supports'); }
  }
  expose(CSSImportRule);

  class CSSFontFaceRule extends CSSRule {
    get style() { return descriptorsOf(stateOf(this, FONT_FACE)); }
    set style(text) { descriptorsOf(stateOf(this, FONT_FACE)).cssText = text; }
  }
  expose(CSSFontFaceRule);

  class CSSConditionRule extends CSSGroupingRule {
    get conditionText() { return factOf(stateOf(this, CONDITION), 'condition'); }
  }
  expose(CSSConditionRule);

  class CSSMediaRule extends CSSConditionRule {
    get media() { return ruleMedia(stateOf(this, MEDIA)); }
    set media(text) { ruleMedia(stateOf(this, MEDIA)).mediaText = text; }
    get matches() {
      var rule = stateOf(this, MEDIA), top = topOf(rule.list);
      return top.sheet !== null && ask(top.sheet, 'attached') !== null &&
        given.matchMedia(factOf(rule, 'condition'));
    }
  }
  expose(CSSMediaRule);

  class CSSSupportsRule extends CSSConditionRule {
    get matches() { return given.supportsCondition(factOf(stateOf(this, SUPPORTS), 'condition')); }
  }
  expose(CSSSupportsRule);

  function containerConditions(rule) { return parse(factOf(rule, 'conditions')); }
  class CSSContainerRule extends CSSConditionRule {
    get containerName() {
      var conditions = containerConditions(stateOf(this, CONTAINER));
      return conditions.length === 1 ? conditions[0].name : '';
    }
    get containerQuery() {
      var conditions = containerConditions(stateOf(this, CONTAINER));
      return conditions.length === 1 ? conditions[0].query : '';
    }
    get conditions() {
      var rule = stateOf(this, CONTAINER);
      return rule.names || (rule.names = freeze(containerConditions(rule)));
    }
  }
  expose(CSSContainerRule);

  class CSSLayerBlockRule extends CSSGroupingRule {
    get name() { return factOf(stateOf(this, LAYER), 'name'); }
  }
  expose(CSSLayerBlockRule);

  class CSSLayerStatementRule extends CSSRule {
    get nameList() {
      var rule = stateOf(this, LAYERS);
      return rule.names || (rule.names = freeze(parse(factOf(rule, 'names'))));
    }
  }
  expose(CSSLayerStatementRule);

  function findFrame(rule, selector) { return factOf(rule, 'frame', `${selector}`); }
  class CSSKeyframesRule extends CSSRule {
    get name() { return factOf(stateOf(this, KEYFRAMES), 'name'); }
    set name(name) { editRule(stateOf(this, KEYFRAMES), 'name', `${name}`); }
    get cssRules() { return rulesOf(stateOf(this, KEYFRAMES)).object; }
    get length() { return lengthOf(rulesOf(stateOf(this, KEYFRAMES))); }
    appendRule(rule) {
      var frames = stateOf(this, KEYFRAMES);
      needArguments(arguments, 1, 'appendRule');
      editRule(frames, 'frame', `${rule}`);
    }
    deleteRule(select) {
      var frames = stateOf(this, KEYFRAMES);
      needArguments(arguments, 1, 'deleteRule');
      var index = findFrame(frames, select);
      if (index !== null) deleteFrom(rulesOf(frames), +index);
    }
    findRule(select) {
      var frames = stateOf(this, KEYFRAMES);
      needArguments(arguments, 1, 'findRule');
      var index = findFrame(frames, select);
      return index === null ? null : ruleAt(rulesOf(frames), +index).object;
    }
  }
  exposeList(CSSKeyframesRule);

  class CSSKeyframeRule extends CSSRule {
    get keyText() { return factOf(stateOf(this, KEYFRAME), 'key'); }
    set keyText(text) {
      if (!editRule(stateOf(this, KEYFRAME), 'key', `${text}`)) {
        throw new DOMException('The text is no keyframe selector', 'SyntaxError');
      }
    }
    get style() { return styleOf(stateOf(this, KEYFRAME)); }
    set style(text) { styleOf(stateOf(this, KEYFRAME)).cssText = text; }
  }
  expose(CSSKeyframeRule);

  class CSSCounterStyleRule extends CSSRule {
    get name() { return factOf(stateOf(this, COUNTER_STYLE), 'name'); }
    set name(name) { editRule(stateOf(this, COUNTER_STYLE), 'name', `${name}`); }
  }
  [['system'], ['symbols'], ['additiveSymbols', 'additive-symbols'], ['negative'], ['prefix'], ['suffix'],
   ['range'], ['pad'], ['speakAs', 'speak-as'], ['fallback']].forEach(function(names) {
    var attribute = names[0], descriptor = names[1] || attribute;
    define(CSSCounterStyleRule.prototype, attribute, Object.getOwnPropertyDescriptor({
      get [attribute]() { return factOf(stateOf(this, COUNTER_STYLE), 'descriptor', descriptor) || ''; },
      set [attribute](text) { editRule(stateOf(this, COUNTER_STYLE), descriptor, `${text}`); }
    }, attribute));
  });
  expose(CSSCounterStyleRule);

  class CSSNamespaceRule extends CSSRule {
    get namespaceURI() { return factOf(stateOf(this, NAMESPACE), 'href'); }
    get prefix() { return factOf(stateOf(this, NAMESPACE), 'name'); }
  }
  expose(CSSNamespaceRule);

  var shapes = { __proto__: null,
    'style': CSSStyleRule.prototype, 'nested-declarations': CSSNestedDeclarations.prototype,
    'import': CSSImportRule.prototype, 'font-face': CSSFontFaceRule.prototype,
    'media': CSSMediaRule.prototype, 'supports': CSSSupportsRule.prototype,
    'container': CSSContainerRule.prototype, 'layer-block': CSSLayerBlockRule.prototype,
    'layer-statement': CSSLayerStatementRule.prototype, 'keyframes': CSSKeyframesRule.prototype,
    'keyframe': CSSKeyframeRule.prototype, 'counter-style': CSSCounterStyleRule.prototype,
    'namespace': CSSNamespaceRule.prototype };
})();
