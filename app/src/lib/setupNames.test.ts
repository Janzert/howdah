import { describe, expect, it } from 'vitest';
import {
  heavyLabel,
  isNamedSetup,
  mainSetups,
  nameText,
  parsePattern,
  rabbitName,
  SETUP_NAMES,
  setupName,
} from './setupNames';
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

  it('names each single setup by its own name', () => {
    for (const n of SETUP_NAMES.filter((n) => isSetupKey(n.pattern))) expect(named(n.pattern)).toBe(nameText(n));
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
    expect(named('RRRRRCRRRHCDEDMH')).toBe('Browni');
    expect(named('RRRRDRRRRHCDECMH')).toBe('Browni (cats and dogs moved)');
  });

  it('leaves other setups and bad keys unnamed', () => {
    expect(named('RRCRRCRRRHDMEDHR')).toBeNull();
    expect(named('RRRDDRRRRHCMECRH')).toBeNull();
    expect(named('not a setup')).toBeNull();
  });

  it('lists Omar, 99of9 and Fritzlein for the menu', () => {
    expect(mainSetups().map((n) => n.name)).toEqual(['Omar', '99of9', 'Fritzlein']);
  });

  it('knows its names, ignoring case and spaces', () => {
    expect(isNamedSetup(' fritzlein ')).toBe(true);
    expect(isNamedSetup('Mine')).toBe(false);
  });
});

describe('rabbit structure names', () => {
  it('names 99of9 rabbits in setups and groups, either way round', () => {
    expect(rabbitName('RRR??RRRR??????R')?.name).toBe('99of9 rabbits');
    expect(rabbitName('RRR??RRRRH?ME?HR')?.name).toBe('99of9 rabbits');
    expect(rabbitName('RRRCCRRRRHDMEDHR')?.name).toBe('99of9 rabbits');
    expect(rabbitName('RRRCCRRRRHDEMDHR')?.name).toBe('99of9 rabbits');
    expect(rabbitName('RRRR?RRRR???????')).toBeNull();
    expect(rabbitName('RRRR?RRR??R??R??')).toBeNull();
    expect(rabbitName('nonsense')).toBeNull();
  });
});

describe('more rabbit names', () => {
  it('names all back and Fritzlein rabbits', () => {
    expect(rabbitName('RRRRRRRR????????')?.name).toBe('All back');
    expect(rabbitName('RRRRRRRRDHCMECHD')?.name).toBe('All back');
    expect(rabbitName('R?R??R?RR?R??R?R')?.name).toBe('Fritzlein rabbits');
    expect(rabbitName('RCRDDRCRRHRMERHR')?.name).toBe('Fritzlein rabbits');
    expect(rabbitName('RRR??RRR??R??R??')).toBeNull();
  });
});

describe('heavy-piece labels', () => {
  const at = (row2: string) => heavyLabel('RRRRRRRR' + row2);
  it('calls E and M central with a horse each wing balanced', () => {
    expect(at('DHCMECHD')).toBe('Balanced');
    expect(at('HDCMECDH')).toBe('Balanced');
    expect(at('CDHMEHDC')).toBe('Balanced');
  });
  it('lists the pieces on the elephant side first', () => {
    expect(at('RMCDECHH')).toBe('EHH/M');
    expect(at('RMCHECHR')).toBe('EHH/M');
    expect(at('RHCDEDMH')).toBe('EMH/H');
    expect(at('HHCDECMR')).toBe('EM/HH');
    expect(at('RHCHECMR')).toBe('EMH/H');
    expect(at('RCCMEDHH')).toBe('EMHH');
  });
  it('goes by halves when the elephant is on a wing', () => {
    expect(at('RHDCMDEH')).toBe('EMH/H');
    expect(at('RHDMCDEH')).toBe('EH/MH');
  });
  it('reads patterns and needs all four pieces', () => {
    expect(heavyLabel('RRR??RRRRM?HE?HR')).toBe('EHH/M');
    expect(heavyLabel('RRR??RRRR??????R')).toBeNull();
  });
});
