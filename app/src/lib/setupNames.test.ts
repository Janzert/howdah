import { describe, expect, it } from 'vitest';
import { isNamedSetup, mainSetups, nameText, parsePattern, SETUP_NAMES, setupName } from './setupNames';
import { ARIMAA_COM_SETUPS, isSetupKey, mirrorKey } from './setupPresets';

const named = (key: string) => {
  const n = setupName(key);
  return n ? nameText(n) : null;
};

describe('setup names', () => {
  it('has well-formed patterns, and real setups for the main ones', () => {
    for (const n of SETUP_NAMES) {
      expect(parsePattern(n.pattern), n.pattern).not.toBeNull();
      if (n.main) expect(isSetupKey(n.pattern), n.pattern).toBe(true);
    }
    expect(parsePattern('RRRR')).toBeNull();
    expect(parsePattern('RRRRRRRRXHCMECHD')).toBeNull();
  });

  it('names each main setup by its own name', () => {
    for (const n of SETUP_NAMES.filter((n) => n.main)) expect(named(n.pattern)).toBe(n.name);
  });

  it('names mirror images and arimaa.com’s default for either color', () => {
    expect(named(mirrorKey('RRRDDRRRRHCMECHR'))).toBe('99of9');
    expect(named(ARIMAA_COM_SETUPS.gold)).toBe('Omar');
    expect(named(ARIMAA_COM_SETUPS.silver)).toBe('Omar');
    expect(named('rrrrrrrrhdcmecdh')).toBe('Old default');
  });

  it('gives the most specific name, then the family', () => {
    expect(named('RRRCCRRRRHDMEDHR')).toBe('99of9 (dogs behind the traps)');
    expect(named('RRRCDRRRRHDMECHR')).toBe('99of9 (cats and dogs moved)');
    expect(named('RDRCCRDRRHRMERHR')).toBe('Fritzlein (cats and dogs moved)');
    expect(named('RRRRDRRRRHCDECMH')).toBe('browni (cats and dogs moved)');
  });

  it('leaves other setups and bad keys unnamed', () => {
    expect(named('RRCRRCRRRHDMEDHR')).toBeNull();
    expect(named('RRRDDRRRRHCMECRH')).toBeNull();
    expect(named('not a setup')).toBeNull();
  });

  it('lists the main setups once each, Omar first', () => {
    const names = mainSetups().map((n) => n.name);
    expect(names[0]).toBe('Omar');
    expect(new Set(names).size).toBe(names.length);
  });

  it('knows its names, ignoring case and spaces', () => {
    expect(isNamedSetup(' fritzlein ')).toBe(true);
    expect(isNamedSetup('Mine')).toBe(false);
  });
});
